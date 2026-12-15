//! The host edges a closed program imports, and what each may throw out of itself. One declaration per host family:
//! the solver reads it for the host rows it proves (`Flow::escape_callee`, `throws`), and the driver's support imports
//! name the same constants (`projection::module::support_edges!`) and call an edge under its handler only where it may
//! throw. So a host edge's throws are written once, here, and nothing else assumes them.
use super::abstract_frame::Effect;
use super::thrown::{Caught, Thrown};

/// A host edge that throws nothing: its operation completes on every input the closed rows pass it.
pub const NONE: Caught = Caught::NONE;
/// The edges that write a line of output.
pub const LINE: Caught = NONE;
/// The edges that read the program's argument vector by a number, or its length.
pub const INPUT: Caught = NONE;
/// The edge that reads the clock.
pub const CLOCK: Caught = NONE;
/// The edges that compare, convert or join primitives' texts.
pub const TEXT: Caught = NONE;
/// The edge that allocates an arena block.
pub const ALLOCATE: Caught = NONE;
/// The edge that registers the image's site table.
pub const IMAGE: Caught = NONE;
/// The edge that throws the value it is passed, of the kind it is passed with.
pub const THROW: Caught = Caught::ALL;
/// The edge that throws the TypeError of a failed call-edge test, an Error record.
pub const TYPE_ERROR: Caught = Caught::of(Thrown::ErrorRecord);

/// The throws of the host edge family `effect` is realized by, `None` where `effect` is no host edge. A host row throws
/// what its family declares here, and nothing else.
pub fn throws(effect: Effect) -> Option<Caught> {
    match effect {
        Effect::Line => Some(LINE),
        Effect::Input(_) => Some(INPUT),
        Effect::Clock | Effect::TimeValue => Some(CLOCK),
        Effect::TextNumber(_) | Effect::Concatenate(_) => Some(TEXT),
        _ => None,
    }
}
