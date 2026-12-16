//! The snapshot form of the coded-error API: its prototypes and brand are restored with the heap.

use super::*;

impl quench_runtime::snapshot::Snap for NodeErrorApi {
    fn snap(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        let Self { brand, prototypes } = self;
        writer.root(*brand)?;
        writer.len(prototypes.len());
        for (&(code, class, presentation), prototype) in prototypes {
            writer.len(
                Code::ALL
                    .iter()
                    .position(|candidate| *candidate == code)
                    .expect("listed code"),
            );
            writer.u8(ERROR_CLASSES
                .iter()
                .position(|candidate| *candidate == class)
                .expect("listed class") as u8);
            writer.u8(ERROR_PRESENTATIONS
                .iter()
                .position(|candidate| *candidate == presentation)
                .expect("listed presentation") as u8);
            writer.root(*prototype)?;
        }
        Ok(())
    }
    fn unsnap(
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<Self> {
        let brand = reader.root()?;
        let mut prototypes = std::collections::HashMap::new();
        for _ in 0..reader.len()? {
            let code = *Code::ALL
                .get(reader.len()?)
                .ok_or("invalid snapshot error code")?;
            let class = *ERROR_CLASSES
                .get(usize::from(reader.u8()?))
                .ok_or("invalid snapshot error class")?;
            let presentation = *ERROR_PRESENTATIONS
                .get(usize::from(reader.u8()?))
                .ok_or("invalid snapshot error presentation")?;
            prototypes.insert((code, class, presentation), reader.root()?);
        }
        Ok(Self { brand, prototypes })
    }
}
