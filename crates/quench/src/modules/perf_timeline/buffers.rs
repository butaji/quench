//! The buffers `performance` keeps: the entries a buffer holds, read back in start order
//! and cleared by name.
use super::*;

pub(super) fn record_text(
    c: &mut Context<'_>,
    entry: RootId,
    field: &str,
) -> Result<Option<String>, RootedError> {
    let Some(record) = slot(c, entry, api::ENTRY_SLOT)? else {
        return Ok(None);
    };
    let value = get(c, record, field)?;
    c.string_text(value)
}

/// `clearEntriesFromBuffer(type, name)`: the buffer's entries named `name`, or all of them.
pub(in crate::modules) fn clear_buffer(c: &mut Context<'_>, buffer: Buffer, name: Option<&str>) {
    let entries = timeline(c, |timeline| std::mem::take(buffer.entries(timeline)));
    let mut kept = Vec::new();
    for entry in entries {
        let keep = match name {
            None => false,
            Some(name) => scoped_text(c, entry, "name").as_deref() != Some(name),
        };
        if keep {
            kept.push(entry);
        } else {
            c.release_root(entry);
        }
    }
    timeline(c, |timeline| *buffer.entries(timeline) = kept);
}

fn scoped_text(c: &mut Context<'_>, entry: RootId, field: &str) -> Option<String> {
    let entry = c.scope_root(entry)?;
    record_text(c, entry, field).ok().flatten()
}

fn start_of(c: &mut Context<'_>, entry: RootId) -> f64 {
    let Ok(Some(record)) = slot(c, entry, api::ENTRY_SLOT) else {
        return f64::NAN;
    };
    get(c, record, "startTime")
        .ok()
        .and_then(|start| number_option(c, start))
        .unwrap_or(f64::NAN)
}

/// `entries` in start order, ties in their given order.
pub(super) fn sorted(c: &mut Context<'_>, entries: Vec<RootId>) -> Outcome {
    let mut keyed = entries
        .into_iter()
        .map(|entry| (start_of(c, entry), entry))
        .collect::<Vec<_>>();
    keyed.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let entries = keyed
        .into_iter()
        .map(|(_, entry)| entry)
        .collect::<Vec<_>>();
    c.array_rooted(&entries)
}

/// `filterBufferMapByNameAndType(name, type)`: the buffered entries of `type` (every buffer
/// when none) named `name`, in start order.
pub(crate) fn buffered_entries(
    c: &mut Context<'_>,
    name: Option<&str>,
    kind: Option<&str>,
) -> Outcome {
    let buffers = match kind {
        None => Buffer::ALL.to_vec(),
        Some(kind) => match Buffer::of(kind) {
            Some(buffer) => vec![buffer],
            None => return c.array_rooted(&[]),
        },
    };
    let retained = timeline(c, |timeline| {
        buffers
            .iter()
            .flat_map(|buffer| buffer.entries(timeline).clone())
            .collect::<Vec<_>>()
    });
    let mut entries = Vec::new();
    for root in retained {
        let Some(entry) = c.scope_root(root) else {
            continue;
        };
        if name.is_none_or(|name| {
            record_text(c, entry, "name").ok().flatten().as_deref() == Some(name)
        }) {
            entries.push(entry);
        }
    }
    sorted(c, entries)
}
