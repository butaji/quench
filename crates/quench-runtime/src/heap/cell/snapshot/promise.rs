//! Snapshot records of promises, and the promise rare parts they name (`PromiseRareTable`).

use super::*;
use crate::heap::{PromiseRare, PromiseRareTable, PromiseRecordParts, StoredHostContext};

impl crate::heap::PromiseCell {
    /// The promise's object, its record's fields and the id of its rare part, which the heap's
    /// slab writes beside the records (`write_promise_rare`).
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &impl ExtrasRead,
    ) -> SnapshotResult<()> {
        let parts = self.record.snapshot_parts();
        // A snapshot holds no module record (`PromiseRuntime::write_snapshot`), so no promise
        // is a module's evaluation promise.
        if parts.module_evaluation {
            return Err(SnapshotError::unsupported("a module evaluation promise"));
        }
        write_object(writer, extras, &self.object)?;
        promise_state::write(writer, parts.state);
        writer.value(parts.first.on_fulfilled);
        writer.value(parts.first.on_rejected);
        writer.value(parts.first.next);
        writer.bool(parts.has_first);
        promise_rejection::write(writer, parts.phase);
        writer.u32(parts.rare);
        Ok(())
    }

    /// Reads a promise `write_snapshot` wrote; `rare` is the restored table its id names.
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        rare: &PromiseRareTable,
    ) -> SnapshotResult<Self> {
        let object = read_object(reader)?;
        let state = promise_state::read(reader)?;
        let first = crate::heap::FirstReaction {
            on_fulfilled: reader.value()?,
            on_rejected: reader.value()?,
            next: reader.value()?,
        };
        let has_first = reader.bool()?;
        let phase = promise_rejection::read(reader)?;
        let id = reader.u32()?;
        if id != crate::heap::side_arena::NO_PART && !rare.is_live(id) {
            return Err(SnapshotError("a promise's rare part is not in the snapshot".into()));
        }
        let record = crate::heap::PromiseRecord::from_snapshot_parts(PromiseRecordParts {
            state,
            first,
            has_first,
            phase,
            module_evaluation: false,
            rare: id,
        })
        .ok_or_else(|| SnapshotError("a promise's state contradicts its reactions or rejection".into()))?;
        Ok(Self { object, record })
    }
}

/// One promise rare part, in the slab's slot order: its host contexts, then the reactions past
/// its first, which are present when the flag says so.
pub(in crate::heap) fn write_promise_rare(
    writer: &mut Writer,
    rare: &PromiseRare,
) -> SnapshotResult<()> {
    writer.u64(rare.host_context.raw());
    writer.u64(rare.first_context.raw());
    writer.bool(rare.more.is_some());
    if let Some(more) = &rare.more {
        writer.len(more.len());
        for reaction in more.iter() {
            write_promise_reaction(writer, reaction);
        }
    }
    Ok(())
}

/// Reads the part `write_promise_rare` wrote.
pub(in crate::heap) fn read_promise_rare(reader: &mut Reader<'_>) -> SnapshotResult<PromiseRare> {
    let host_context = StoredHostContext::from_raw(reader.u64()?);
    let first_context = StoredHostContext::from_raw(reader.u64()?);
    let more = if reader.bool()? {
        let count = reader.len()?;
        let mut reactions = crate::heap::PendingReactions::default();
        for _ in 0..count {
            reactions.push(read_promise_reaction(reader)?);
        }
        Some(Box::new(reactions))
    } else {
        None
    };
    Ok(PromiseRare {
        host_context,
        first_context,
        more,
    })
}

/// One reaction of a snapshotted promise: its two handlers, its chained promise and its host context.
fn write_promise_reaction(writer: &mut Writer, reaction: &crate::heap::PromiseReaction) {
    writer.value(reaction.on_fulfilled);
    writer.value(reaction.on_rejected);
    writer.value(reaction.next);
    writer.u64(reaction.execution_context.raw());
}

/// Reads the reaction `write_promise_reaction` wrote.
fn read_promise_reaction(reader: &mut Reader<'_>) -> SnapshotResult<crate::heap::PromiseReaction> {
    Ok(crate::heap::PromiseReaction {
        on_fulfilled: reader.value()?,
        on_rejected: reader.value()?,
        next: reader.value()?,
        execution_context: StoredHostContext::from_raw(reader.u64()?),
    })
}
