//! The invocations of `stencils/call_rows.rs`'s `direct_row!` and `reload_row!` macros, generated from the pinned
//! places (`codes.rs`) instead of typed one per row. `build.rs` writes them to the files `QUENCH_STENCIL_CALL_ROWS`
//! names, which `call_rows.rs` includes in place of its own lists. `build.rs` splits them by weight into call shards (`Family::Call`), each compiling its slice.

use crate::call_name;
use crate::library::{DOUBLE_PINS, INT_PINS, PIN, PINF};
use std::{fmt::Write, num::NonZeroU8};

/// The most arguments a direct call row takes: its frame's window slots past the pinned leading ones (`DirectFrame::argument_words`).
const DIRECT_ARGC_MAX: u8 = 6;

/// The identity checks a direct row is built with: the unchecked variant has the `_unchecked` suffix.
const DIRECT_CHECKS: [bool; 2] = [true, false];

/// Every `direct_row!` (each argument count, mode and identity check), then a `reload_row!` for every pinned place, named by it.
/// Each direct row with arguments has a `_window` twin that reads no places (`PLACED` false): the planner names it when no
/// leading argument is pinned, which is the common call. A call with no arguments has only the general row.
pub(super) fn each(mut emit: impl FnMut(Call)) {
    for argc in 0..=DIRECT_ARGC_MAX {
        for mode in call_name::MODES {
            let sloppy = mode.to_uppercase();
            for checked in DIRECT_CHECKS {
                let name = |window| call_name::direct(argc, mode, checked, window);
                let row = |window, placed| {
                    format!(
                        "direct_row!({}, {argc}, {sloppy}, {checked}, {placed});\n",
                        name(window)
                    )
                };
                out += &row(false, true);
                if argc > 0 {
                    out += &row(true, false);
                }
            }
        }
    }
    for place in (PIN..PIN + INT_PINS).chain(PINF..PINF + DOUBLE_PINS) {
        out += &format!("reload_row!({}, {place});\n", call_name::reload(place));
    }
}
