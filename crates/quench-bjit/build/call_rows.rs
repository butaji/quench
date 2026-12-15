//! The invocations of `stencils/call_rows.rs`'s `direct_row!` and `reload_row!` macros, generated from the pinned
//! places (`codes.rs`) instead of typed one per row. `build.rs` writes them to the files `QUENCH_STENCIL_CALL_ROWS`
//! names, which `call_rows.rs` includes in place of its own lists. `build.rs` splits them by weight into call shards (`Family::Call`), each compiling its slice.

use super::{Instance, Needs};
use crate::library::{DOUBLE_PINS, INT_PINS, PIN, PINF};

/// The most arguments a direct call row takes: its frame's window slots past the pinned leading ones (`DirectFrame::argument_words`).
const DIRECT_ARGC_MAX: usize = 6;

/// The modes a direct call row is built in: its name's suffix and its receiver binding (`call_rows.rs`'s
/// `STRICT`, `SLOPPY`, `LEXICAL`).
const DIRECT_MODES: [(&str, &str); 3] = [
    ("strict", "STRICT"),
    ("sloppy", "SLOPPY"),
    ("lexical", "LEXICAL"),
];

/// The identity checks a direct row is built with: its name's suffix (only the unchecked variant has one) and whether it checks the callee register.
const DIRECT_CHECKS: [(&str, bool); 2] = [("", true), ("_unchecked", false)];

/// Every `direct_row!` (each argument count, mode and identity check), then a `reload_row!` for every pinned place, named by it.
/// Each direct row with arguments has a `_window` twin that reads no places (`PLACED` false): the planner names it when no
/// leading argument is pinned, which is the common call. A call with no arguments has only the general row.
pub(super) fn append_to(out: &mut Vec<Instance>) {
    for argc in 0..=DIRECT_ARGC_MAX {
        for (mode, receiver) in DIRECT_MODES {
            for (suffix, checked) in DIRECT_CHECKS {
                let direct = |placed: bool| {
                    let window = if placed { "" } else { "_window" };
                    Instance {
                        body: format!(
                            "direct_row!(call_direct_a{argc}_{mode}{suffix}{window}, {argc}, {receiver}, {checked}, {placed});\n"
                        ),
                        needs: Needs::DIRECT_CALL,
                    }
                };
                out.push(direct(true));
                if argc > 0 {
                    out.push(direct(false));
                }
            }
        }
    }
    for place in (PIN..PIN + INT_PINS).chain(PINF..PINF + DOUBLE_PINS) {
        out.push(Instance {
            body: format!("reload_row!(reload_{place}, {place});\n"),
            needs: Needs::RELOAD,
        });
    }
}
