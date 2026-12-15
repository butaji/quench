//! The invocations of `stencils/call_rows.rs`'s `direct_row!` and `reload_row!` macros, generated from the pinned
//! places (`codes.rs`) instead of typed one per row. `build.rs` writes them to the files `QUENCH_STENCIL_CALL_ROWS`
//! names, which `call_rows.rs` includes in place of its own lists. `build.rs` splits them by weight into call shards (`Family::Call`), each compiling its slice.

use crate::library::{DOUBLE_PINS, INT_PINS, PIN, PINF};
use std::{fmt::Write, num::NonZeroU8};

/// The most arguments a direct call row takes: its frame's window slots past the pinned leading ones (`DirectFrame::argument_words`).
const DIRECT_ARGC_MAX: u8 = 6;

#[derive(Clone, Copy)]
enum Receiver {
    Strict,
    Sloppy,
    Lexical,
}

enum Arguments {
    Placed(u8),
    Window(NonZeroU8),
}

pub(super) struct Direct {
    receiver: Receiver,
    checked: bool,
    args: Arguments,
}

pub(super) enum Call {
    Direct(Direct),
    Reload(u8),
}

impl Call {
    pub(super) fn emit(&self, out: &mut String) {
        match self {
            Self::Direct(Direct { receiver, checked, args }) => {
                let (mode, receiver) = match receiver {
                    Receiver::Strict => ("strict", "STRICT"),
                    Receiver::Sloppy => ("sloppy", "SLOPPY"),
                    Receiver::Lexical => ("lexical", "LEXICAL"),
                };
                let suffix = if *checked { "" } else { "_unchecked" };
                let (argc, window, placed) = match args {
                    Arguments::Placed(count) => (*count, "", true),
                    Arguments::Window(count) => (count.get(), "_window", false),
                };
                writeln!(out, "direct_row!(call_direct_a{argc}_{mode}{suffix}{window}, {argc}, {receiver}, {checked}, {placed});")
            }
            Self::Reload(place) => writeln!(out, "reload_row!(reload_{place}, {place});"),
        }.unwrap();
    }
}

/// Every `direct_row!` (each argument count, mode and identity check), then a `reload_row!` for every pinned place, named by it.
/// Each direct row with arguments has a `_window` twin that reads no places (`PLACED` false): the planner names it when no
/// leading argument is pinned, which is the common call. A call with no arguments has only the general row.
pub(super) fn each(mut emit: impl FnMut(Call)) {
    for argc in 0..=DIRECT_ARGC_MAX {
        for receiver in [Receiver::Strict, Receiver::Sloppy, Receiver::Lexical] {
            for checked in [true, false] {
                let direct = |args| {
                    Call::Direct(Direct {
                        receiver,
                        checked,
                        args,
                    })
                };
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
