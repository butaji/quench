//! The input history: recording a line and stepping through earlier lines.

use super::slot::Slot;
use super::{NO_HISTORY_ENTRY, call_slot, text, units_of};
use crate::modules::js::{Context, Outcome, call_method, get, get_slot, put};
use crate::modules::stream_shared_vm::{emit, number, put_number, truthy_member};
use quench_runtime::{RootId, RootedError};

fn trimmed_is_empty(units: &[u16]) -> bool {
    String::from_utf16_lossy(units).trim().is_empty()
}

/// `[kAddHistory]()`: record the line and return it as history now holds it.
pub(crate) fn add_history(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let line = get(c, this, "line")?;
    let units = units_of(c, line)?;
    if units.is_empty() {
        return Ok(text(c, ""));
    }
    if number(c, this, "historySize")? == 0.0 || trimmed_is_empty(&units) {
        return Ok(line);
    }
    let history = get(c, this, "history")?;
    let first = get(c, history, "0")?;
    if number(c, history, "length")? == 0.0 || !c.strict_equal_rooted(first, line)? {
        if truthy_member(c, this, "removeHistoryDuplicates")? {
            let index = call_method(c, history, "indexOf", &[line])?;
            if c.to_number(index)? != -1.0 {
                let one = c.number(1.0);
                call_method(c, history, "splice", &[index, one])?;
            }
        }
        call_method(c, history, "unshift", &[line])?;
        if number(c, history, "length")? > number(c, this, "historySize")? {
            call_method(c, history, "pop", &[])?;
        }
    }
    put_number(c, this, "historyIndex", NO_HISTORY_ENTRY)?;
    let line = get(c, history, "0")?;
    emit(c, this, "history", &[history])?;
    Ok(line)
}

/// Show history entry `index` (`history.length` and `-1` show the search text).
fn show_history(c: &mut Context<'_>, this: RootId, step: f64) -> Result<(), RootedError> {
    let history = get(c, this, "history")?;
    let length = number(c, history, "length")?;
    let search = get_slot(c, this, Slot::SubstringSearch)?;
    let search = if c.truthy_rooted(search)? {
        units_of(c, search)?
    } else {
        Vec::new()
    };
    let line = get(c, this, "line")?;
    let mut index = number(c, this, "historyIndex")? + step;
    while index >= 0.0 && index < length {
        let key = c.number(index);
        let entry = c.get_property_rooted(history, key)?;
        let units = units_of(c, entry)?;
        if units.starts_with(&search) && !c.strict_equal_rooted(line, entry)? {
            break;
        }
        index += step;
    }
    let shown = if index < 0.0 || index >= length {
        c.string_units_rooted(&search)
    } else {
        let key = c.number(index);
        c.get_property_rooted(history, key)?
    };
    put(c, this, "line", shown)?;
    put_number(c, this, "historyIndex", index)?;
    let length = units_of(c, shown)?.len();
    put_number(c, this, "cursor", length as f64)?;
    call_slot(c, this, Slot::RefreshLine, &[]).map(drop)
}

/// `[kHistoryNext]()`: a newer entry.
pub(crate) fn history_next(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if number(c, this, "historyIndex")? >= 0.0 {
        show_history(c, this, -1.0)?;
    }
    Ok(c.undefined())
}

/// `[kHistoryPrev]()`: an older entry.
pub(crate) fn history_prev(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let history = get(c, this, "history")?;
    let length = number(c, history, "length")?;
    if number(c, this, "historyIndex")? < length && length > 0.0 {
        show_history(c, this, 1.0)?;
    }
    Ok(c.undefined())
}
