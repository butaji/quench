//! The invocations of `stencils/call_rows.rs`'s `direct_row!` and `reload_row!` macros, generated from the pinned
//! places (`codes.rs`) instead of typed one per row. `build.rs` writes them to the files `QUENCH_STENCIL_CALL_ROWS`
//! names, which `call_rows.rs` includes in place of its own lists. `build.rs` splits them by weight into call shards (`Family::Call`), each compiling its slice.

use crate::library::{DOUBLE_PINS, INT_PINS, PIN, PINF};
use std::fmt::Write;
use crate::{DirectArgs, call_name::ThisRow, direct_args::MAX_DIRECT_ARGC};

pub(super) enum Call {
    Direct {
        receiver: ThisRow,
        checked: bool,
        args: DirectArgs,
    },
    Reload(u8),
}

impl Call {
    pub(super) fn emit(&self, out: &mut impl Write) {
        match self {
            Self::Direct {
                receiver,
                checked,
                args,
            } => {
                let (argc, placed) = args.parts();
                out.write_str("direct_row!(").unwrap();
                receiver.write_symbol(out, *args, *checked);
                let mode = receiver.names().1;
                writeln!(out, ", {argc}, {mode}, {checked}, {placed});")
            }
            Self::Reload(place) => writeln!(out, "reload_row!({}, {place});", crate::call_name::reload(*place)),
        }
        .unwrap();
    }
}

/// Every `direct_row!` (each argument count, mode and identity check), then a `reload_row!` for every pinned place, named by it.
/// Each direct row with arguments has a `_window` twin that reads no places (`PLACED` false): the planner names it when no
/// leading argument is pinned, which is the common call. A call with no arguments has only the general row.
pub(super) fn each(mut emit: impl FnMut(Call)) {
    for argc in 0..=u8::try_from(MAX_DIRECT_ARGC).expect("direct arity fits the opcode") {
        for receiver in [ThisRow::Strict, ThisRow::Sloppy, ThisRow::Lexical] {
            for checked in [true, false] {
                for pinned in [true, false] {
                    let args = DirectArgs::new(argc, pinned).unwrap();
                    if args.parts().1 == pinned {
                        emit(Call::Direct {
                            receiver,
                            checked,
                            args,
                        });
                    }
                }
            }
        }
    }
    for place in (PIN..PIN + INT_PINS).chain(PINF..PINF + DOUBLE_PINS) {
        emit(Call::Reload(place));
    }
}
