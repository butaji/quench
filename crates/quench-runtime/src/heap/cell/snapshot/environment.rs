//! Snapshot records of environments and the scopes they own.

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
        // The scope's two words; an owned scope's contents are in the scope slab.
        let (tag, id) = scope.words();
        writer.u32(tag);
        writer.u32(id);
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
        let (tag, id) = (reader.u32()?, reader.u32()?);
        Ok(Self {
            parent,
            function,
            slots: EnvironmentSlots(slots),
            scope: EnvironmentScopeRef::from_words(tag, id),
        })
    }
}

/// Writes an owned scope, the value of a slot of the scope slab (`write_slab`).
pub(in crate::heap) fn write_environment_scope(
    writer: &mut Writer,
    scope: &EnvironmentScope,
) -> SnapshotResult<()> {
    let EnvironmentScope {
        program,
        root_eval_scope,
        binding_site_pc,
        dynamic_bindings,
        with_objects,
    } = scope;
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
    Ok(())
}

/// Reads the scope `write_environment_scope` wrote.
pub(in crate::heap) fn read_environment_scope(
    reader: &mut Reader<'_>,
) -> SnapshotResult<EnvironmentScope> {
    let has_program = reader.bool()?;
    let program = reader.u32()?;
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
    Ok(EnvironmentScope {
        program: has_program.then_some(program),
        root_eval_scope,
        binding_site_pc: has_pc.then_some(pc),
        dynamic_bindings,
        with_objects,
    })
}
