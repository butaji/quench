//! The promise rare parts a snapshot keeps in a slab (`PromiseRareTable`). Promise records are
//! record images (`records::image`), so they have no encoding here.

use super::*;
use crate::heap::{PromiseRare, StoredHostContext};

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
