//! Snapshot records of promises and their reactions.

use super::*;

impl crate::heap::PromiseCell {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        let record = &self.record;
        let (state, result, rejection, host_context) = (
            record.state(),
            record.result(),
            record.rejection(),
            record.host_context(),
        );
        // A snapshot holds no module record (`PromiseRuntime::write_snapshot`), so no promise
        // is a module's evaluation promise.
        if record.module_evaluation {
            return Err(SnapshotError::unsupported("a module evaluation promise"));
        }
        write_object(writer, extras, elements, &self.object)?;
        promise_state::write(writer, state);
        writer.value(result);
        writer.len(record.reactions().count());
        for reaction in record.reactions() {
            writer.value(reaction.on_fulfilled);
            writer.value(reaction.on_rejected);
            writer.value(reaction.next);
            writer.bool(reaction.execution_context.get().is_some());
            if let Some(context) = reaction.execution_context.get() {
                writer.u64(context.0);
            }
        }
        let (phase, id) = rejection.parts();
        promise_rejection::write(writer, phase);
        writer.u64(id.map_or(0, std::num::NonZeroU64::get));
        writer.bool(host_context.get().is_some());
        if let Some(context) = host_context.get() {
            writer.u64(context.0);
        }
        Ok(())
    }

    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> SnapshotResult<Self> {
        let object = read_object(reader, extras, arena)?;
        let state = promise_state::read(reader)?;
        let result = reader.value()?;
        let reactions = read_list(reader, read_promise_reaction)?;
        let phase = promise_rejection::read(reader)?;
        let rejection = crate::heap::PromiseRejectionState::from_parts(
            phase,
            std::num::NonZeroU64::new(reader.u64()?),
        )
        .ok_or_else(|| SnapshotError("a reported promise rejection has no identifier".into()))?;
        let host_context = if reader.bool()? {
            Some(crate::HostExecutionContext(reader.u64()?))
        } else {
            None
        }
        .into();
        let record = crate::heap::PromiseRecord::from_parts(
            state,
            result,
            reactions.into(),
            rejection,
            host_context,
        )
        .ok_or_else(|| {
            SnapshotError("a promise's state contradicts its result or reactions".into())
        })?;
        Ok(Self { object, record })
    }
}

/// One reaction of a snapshotted promise: its two handlers, its chained promise and its host context.
fn read_promise_reaction(reader: &mut Reader<'_>) -> SnapshotResult<crate::heap::PromiseReaction> {
    Ok(crate::heap::PromiseReaction {
        on_fulfilled: reader.value()?,
        on_rejected: reader.value()?,
        next: reader.value()?,
        execution_context: if reader.bool()? {
            Some(crate::HostExecutionContext(reader.u64()?))
        } else {
            None
        }
        .into(),
    })
}
