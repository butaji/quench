//! Snapshot records of environments and the scopes they hold.

use super::*;

impl EnvironmentRecord {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            parent,
            function,
            slots,
            scope,
        } = self;
        writer.value(*parent);
        writer.u32(*function);
        writer.bool(slots.0.marked());
        writer.len(slots.0.len());
        for slot in slots.0.iter() {
            writer.value(slot.0);
        }
        scope.write_snapshot(writer);
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let parent = reader.value()?;
        let function = reader.u32()?;
        let marked = reader.bool()?;
        // Read straight into the record's own slice: no list of values copied over.
        let mut slots = crate::heap::ThinBoxSlice::from_exact_iter(
            reader
                .u64_iter()?
                .map(|bits| EnvironmentSlot(Value::from_bits(bits))),
        );
        if marked {
            slots.mark();
        }
        Ok(Self {
            parent,
            function,
            slots: EnvironmentSlots(slots),
            scope: EnvironmentScopeRef::read_snapshot(reader)?,
        })
    }
}

impl EnvironmentScopeRef {
    fn write_snapshot(&self, writer: &mut Writer) {
        match self.scope() {
            None => {
                writer.u8(0);
                writer.bool(self.program().is_some());
                writer.u32(self.program().unwrap_or(0));
            }
            Some(EnvironmentScope {
                program,
                root_eval_scope,
                binding_site_pc,
                dynamic_bindings,
                with_objects,
            }) => {
                writer.u8(1);
                writer.bool(program.is_some());
                writer.u32(program.unwrap_or(0));
                writer.bool(*root_eval_scope);
                writer.bool(binding_site_pc.is_some());
                writer.u32(binding_site_pc.unwrap_or(0));
                match dynamic_bindings {
                    EnvironmentBindings::Owned(bindings) => {
                        writer.u8(0);
                        writer.len(bindings.len());
                        for (atom, value) in bindings {
                            writer.u32(*atom);
                            writer.value(*value);
                        }
                    }
                    EnvironmentBindings::Shared(value) => {
                        writer.u8(1);
                        writer.value(*value);
                    }
                }
                writer.values(with_objects);
            }
        }
    }

    fn read_snapshot(
        reader: &mut Reader<'_>,
    ) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let has_program = reader.bool()?;
        let program = reader.u32()?;
        let program = has_program.then_some(program);
        match tag {
            0 => Self::inline(program)
                .ok_or_else(|| SnapshotError("invalid snapshot inline scope".into())),
            1 => {
                let root_eval_scope = reader.bool()?;
                let has_pc = reader.bool()?;
                let pc = reader.u32()?;
                let dynamic_bindings = match reader.u8()? {
                    0 => EnvironmentBindings::Owned(read_list(reader, |reader| {
                        Ok((reader.u32()?, reader.value()?))
                    })?),
                    1 => EnvironmentBindings::Shared(reader.value()?),
                    _ => return Err(SnapshotError("invalid snapshot scope bindings".into())),
                };
                let with_objects = reader.values()?.into_boxed_slice();
                Ok(Self::boxed(EnvironmentScope {
                    program,
                    root_eval_scope,
                    binding_site_pc: has_pc.then_some(pc),
                    dynamic_bindings,
                    with_objects,
                }))
            }
            _ => Err(SnapshotError("invalid snapshot scope".into())),
        }
    }
}
