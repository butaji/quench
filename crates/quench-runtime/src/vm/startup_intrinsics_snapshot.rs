//! The startup intrinsics as a snapshot writes and reads them.

use super::{SealedHolder, StartupIntrinsics};
use quench_edge::ShapeId;

impl StartupIntrinsics {
    /// The sealed holders for a snapshot (`crate::snapshot`); a snapshot is taken outside every
    /// `enter_startup_intrinsics`, so nothing is swapped.
    pub(in crate::vm) fn write_snapshot(
        &self,
        writer: &mut crate::snapshot::Writer,
    ) -> crate::snapshot::SnapshotResult<()> {
        let Self {
            holders,
            depth,
            swapped,
            regexp,
            roots_old: _,
        } = self;
        if *depth != 0 || !swapped.is_empty() || regexp.is_some() {
            return Err(crate::snapshot::SnapshotError::unsupported(
                "a startup intrinsics scope",
            ));
        }
        writer.len(holders.len());
        for SealedHolder {
            holder,
            shape,
            values,
            roots,
        } in holders
        {
            writer.value(*holder);
            writer.u32(shape.raw());
            writer.values(values);
            // Roots not yet derived are written empty and derived again after reading.
            writer.values(roots.get().map_or(&[][..], |roots| &roots[..]));
        }
        Ok(())
    }

    pub(in crate::vm) fn read_snapshot(
        reader: &mut crate::snapshot::Reader<'_>,
    ) -> crate::snapshot::SnapshotResult<Self> {
        let holders = crate::snapshot::read_list(reader, |reader| {
            Ok(SealedHolder {
                holder: reader.value()?,
                shape: ShapeId::from_raw(reader.u32()?),
                values: reader.values()?.into(),
                roots: Some(reader.values()?)
                    .filter(|roots| !roots.is_empty())
                    .map_or_else(std::cell::OnceCell::new, |roots| std::cell::OnceCell::from(roots.into_boxed_slice())),
            })
        })?;
        Ok(Self {
            holders,
            depth: 0,
            swapped: Vec::new(),
            regexp: None,
            roots_old: false,
        })
    }
}
