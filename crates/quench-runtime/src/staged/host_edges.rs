//! The host edges a closed program imports, and what each may throw out of itself. One table, declared here: each row
//! names an edge's symbol, its parameters and results as machine wires, and what it may throw. The solver reads the
//! throws for the host rows it proves (`Flow::escape_callee`, `throws`); the AOT projection imports every row by its
//! symbol (`projection::module`), and the closed frames call an edge by its `HostEdge` id through their `EdgeEmitter`
//! (`compiled::closed::edges`). So an edge's signature and throws are written once, here, and nothing else assumes them.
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

/// The machine wire of one edge parameter or result: the closed layer's machine types, named by the runtime so the
/// table is one. `I64` is a word, and a sign-extended int32 where an edge takes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    I8,
    I32,
    I64,
    F64,
}

/// One host edge's declaration: the symbol the image imports it by, its parameters and results, and what it may throw.
#[derive(Clone, Copy)]
pub struct EdgeRow {
    pub symbol: &'static str,
    pub params: &'static [Wire],
    pub returns: &'static [Wire],
    pub throws: Caught,
}

macro_rules! host_edges {
    ($($name:ident => ($symbol:expr, $params:expr, $returns:expr, $throws:expr)),+ $(,)?) => {
        /// A host edge a closed program imports, by its position in the table (declaration order).
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u32)]
        pub enum HostEdge { $($name),+ }

        impl HostEdge {
            /// Every edge, in declaration order: the image declares its imports in this order.
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            /// The declaration of this edge.
            pub fn row(self) -> &'static EdgeRow {
                const ROWS: &[EdgeRow] = &[$(EdgeRow { symbol: $symbol, params: $params, returns: $returns, throws: $throws }),+];
                &ROWS[self as usize]
            }
        }
    };
}

host_edges! {
    LineInteger => ("quench_line_integer", &[Wire::I64], &[], LINE),
    LineNumber => ("quench_line_number", &[Wire::F64], &[], LINE),
    LineString => ("quench_line_string", &[Wire::I64], &[], LINE),
    LineSpace => ("quench_line_space", &[], &[], LINE),
    LineEnd => ("quench_line_end", &[], &[], LINE),
    ArgumentCount => ("quench_argument_count", &[], &[Wire::I32], INPUT),
    ArgumentString => ("quench_argument_string", &[Wire::F64], &[Wire::I64], INPUT),
    StringsEqual => ("quench_strings_equal", &[Wire::I64, Wire::I64], &[Wire::I8], TEXT),
    StringNumber => ("quench_string_value_number", &[Wire::I64], &[Wire::F64], TEXT),
    TextBegin => ("quench_text_begin", &[], &[], TEXT),
    TextString => ("quench_text_string_value", &[Wire::I64], &[], TEXT),
    TextNumber => ("quench_text_number", &[Wire::F64], &[], TEXT),
    TextValue => ("quench_text_string", &[], &[Wire::I64], TEXT),
    Allocate => ("quench_arena_allocate", &[Wire::I64], &[Wire::I64], ALLOCATE),
    TimeValue => ("quench_time_value", &[], &[Wire::F64], CLOCK),
    Sites => ("quench_sites", &[Wire::I64, Wire::I64], &[], IMAGE),
    Throw => ("quench_throw", &[Wire::I64, Wire::I32], &[], THROW),
    // Raises the TypeError of a call edge's failed test (`EdgeTest::WordIn`, `EdgeTest::Never`): it never returns.
    TypeError => ("quench_type_error", &[], &[], TYPE_ERROR),
}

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
