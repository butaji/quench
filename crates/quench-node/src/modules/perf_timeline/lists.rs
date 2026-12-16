//! Lists: `PerformanceObserverEntryList`, the list an observer's callback receives, with its
//! `getEntries*` methods.
use super::*;

fn list_entries(c: &mut Context<'_>, receiver: RootId) -> Result<Vec<RootId>, RootedError> {
    let entries = receiver_slot(c, receiver, api::LIST_SLOT, "PerformanceObserverEntryList")?;
    c.array_like_values_rooted(entries)
}

pub(crate) fn list_get_entries(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let entries = list_entries(c, receiver)?;
    c.array_rooted(&entries)
}

fn filtered(
    c: &mut Context<'_>,
    entries: Vec<RootId>,
    name: Option<&str>,
    kind: Option<&str>,
) -> Outcome {
    let mut kept = Vec::new();
    for entry in entries {
        let name_matches = match name {
            Some(name) => {
                let value = get(c, entry, "name")?;
                c.string_text(value)?.as_deref() == Some(name)
            }
            None => true,
        };
        let kind_matches = match kind {
            Some(kind) => {
                let value = get(c, entry, "entryType")?;
                c.string_text(value)?.as_deref() == Some(kind)
            }
            None => true,
        };
        if name_matches && kind_matches {
            kept.push(entry);
        }
    }
    c.array_rooted(&kept)
}

pub(crate) fn list_get_entries_by_type(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let entries = list_entries(c, receiver)?;
    let Some(&kind) = args.first() else {
        return Err(missing_args(c, &["type"]));
    };
    let kind = to_text(c, kind)?;
    filtered(c, entries, None, Some(&kind))
}

pub(crate) fn list_get_entries_by_name(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let entries = list_entries(c, receiver)?;
    let Some(&name) = args.first() else {
        return Err(missing_args(c, &["name"]));
    };
    let name = to_text(c, name)?;
    let kind = arg(c, args, 1);
    let kind = if is_nullish(c, kind) {
        None
    } else {
        c.string_text(kind)?
    };
    filtered(c, entries, Some(&name), kind.as_deref())
}

pub(crate) fn list_inspect(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    inspect_as(c, receiver, args, "PerformanceObserverEntryList", |c| {
        let entries = list_entries(c, receiver)?;
        c.array_rooted(&entries)
    })
}
