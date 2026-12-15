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

/// The arguments a direct row reads: `Placed` reads its leading pinned places, `Window` (the `_window` twin) reads none.
enum Arguments {
    Placed(u8),
    Window(NonZeroU8),
}

/// One direct call row: its receiver mode (`call_name::MODES`), identity check and arguments.
pub(super) struct Direct {
    mode: &'static str,
    checked: bool,
    args: Arguments,
}

/// One row of `call_rows.rs`: a direct row, or the reload of a pinned place.
pub(super) enum Call {
    Direct(Direct),
    Reload(u8),
}

impl Call {
    pub(super) fn emit(&self, out: &mut String) {
        match self {
            Self::Direct(Direct { mode, checked, args }) => {
                let (argc, window, placed) = match args {
                    Arguments::Placed(count) => (*count, false, true),
                    Arguments::Window(count) => (count.get(), true, false),
                };
                let name = call_name::direct(usize::from(argc), mode, *checked, window);
                let receiver = mode.to_uppercase();
                writeln!(out, "direct_row!({name}, {argc}, {receiver}, {checked}, {placed});").unwrap();
            }
            Self::Reload(place) => {
                writeln!(out, "reload_row!({}, {place});", call_name::reload(*place)).unwrap();
            }
        }
    }
}

/// Every `direct_row!` (each argument count, mode and identity check), then a `reload_row!` for every pinned place, named by it.
/// Each direct row with arguments has a `_window` twin that reads no places (`PLACED` false): the planner names it when no
/// leading argument is pinned, which is the common call. A call with no arguments has only the general row.
pub(super) fn each(mut emit: impl FnMut(Call)) {
    for argc in 0..=DIRECT_ARGC_MAX {
        for mode in call_name::MODES {
            for checked in DIRECT_CHECKS {
                let direct = |args| Call::Direct(Direct { mode, checked, args });
                emit(direct(Arguments::Placed(argc)));
                if let Some(count) = NonZeroU8::new(argc) {
                    emit(direct(Arguments::Window(count)));
                }
            }
        }
    }
    for place in (PIN..PIN + INT_PINS).chain(PINF..PINF + DOUBLE_PINS) {
        emit(Call::Reload(place));
    }
}
