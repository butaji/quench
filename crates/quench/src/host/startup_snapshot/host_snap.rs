//! The host values a snapshot writes and reads whole: `HostSnap`, its impls for the host's
//! own types, and the macro that writes a struct field by field.

use quench_runtime::{HostWeakRoot, RootId, SnapshotReader, SnapshotWriter};
use std::collections::HashMap;
use std::hash::Hash;

/// A host value a snapshot writes and reads whole.
pub(crate) trait HostSnap: Sized {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String>;
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String>;
}

macro_rules! host_snap_primitive {
    ($($ty:ty: $write:ident, $read:ident;)*) => {$(
        impl HostSnap for $ty {
            fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
                writer.$write(*self);
                Ok(())
            }
            fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
                reader.$read()
            }
        }
    )*};
}

host_snap_primitive! {
    bool: bool, bool;
    u8: u8, u8;
    u32: u32, u32;
    u64: u64, u64;
    f64: f64, f64;
}

impl HostSnap for usize {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.len(*self);
        Ok(())
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        reader.len()
    }
}

impl HostSnap for String {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.str(self);
        Ok(())
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        reader.string()
    }
}

impl HostSnap for std::path::PathBuf {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.str(self.to_str().ok_or("a snapshot path is not Unicode")?);
        Ok(())
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        reader.string().map(Self::from)
    }
}

impl HostSnap for RootId {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.root(*self)
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        reader.root()
    }
}

impl HostSnap for HostWeakRoot {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.weak_root(self)
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        reader.weak_root()
    }
}

impl<T: HostSnap> HostSnap for Option<T> {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.bool(self.is_some());
        self.as_ref().map_or(Ok(()), |value| value.write(writer))
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        if reader.bool()? {
            T::read(reader).map(Some)
        } else {
            Ok(None)
        }
    }
}

impl<T: HostSnap> HostSnap for Vec<T> {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.len(self.len());
        self.iter().try_for_each(|value| value.write(writer))
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        (0..reader.len()?).map(|_| T::read(reader)).collect()
    }
}

impl<T: HostSnap, const N: usize> HostSnap for [T; N] {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.iter().try_for_each(|value| value.write(writer))
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        let values = (0..N)
            .map(|_| T::read(reader))
            .collect::<Result<Vec<_>, _>>()?;
        values
            .try_into()
            .map_err(|_| "snapshot array length".to_owned())
    }
}

impl<A: HostSnap, B: HostSnap> HostSnap for (A, B) {
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.0.write(writer)?;
        self.1.write(writer)
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        Ok((A::read(reader)?, B::read(reader)?))
    }
}

impl<K: HostSnap + Eq + Hash, V: HostSnap, S: std::hash::BuildHasher + Default> HostSnap
    for HashMap<K, V, S>
{
    fn write(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        writer.len(self.len());
        self.iter().try_for_each(|(key, value)| {
            key.write(writer)?;
            value.write(writer)
        })
    }
    fn read(reader: &mut SnapshotReader<'_, '_>) -> Result<Self, String> {
        let len = reader.len()?;
        let mut map = Self::with_capacity_and_hasher(len, S::default());
        for _ in 0..len {
            let key = K::read(reader)?;
            map.insert(key, V::read(reader)?);
        }
        Ok(map)
    }
}

/// `HostSnap` for a struct, field by field; every field must be listed.
macro_rules! host_snap_struct {
    ($ty:ty { $($field:ident),* $(,)? }) => {
        impl $crate::host::startup_snapshot::HostSnap for $ty {
            fn write(&self, writer: &mut quench_runtime::SnapshotWriter<'_>) -> Result<(), String> {
                let Self { $($field),* } = self;
                $( $crate::host::startup_snapshot::HostSnap::write($field, writer)?; )*
                Ok(())
            }
            fn read(reader: &mut quench_runtime::SnapshotReader<'_, '_>) -> Result<Self, String> {
                Ok(Self { $($field: $crate::host::startup_snapshot::HostSnap::read(reader)?),* })
            }
        }
    };
}
pub(crate) use host_snap_struct;
