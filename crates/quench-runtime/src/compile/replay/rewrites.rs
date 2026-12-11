//! The rewrites a function's replay runs, and the ranges of rewrites a program's load left to its functions.
use super::*;

/// What a replay of one function reads beyond the program.
pub(crate) struct FunctionReplay {
    /// The cursors the load compiled the function from.
    pub(in crate::compile) entry: TableCursors,
    pub(in crate::compile) call: ReplayCall,
    pub(in crate::compile) layout: super::super::capture_layout::LayoutInputs,
    /// The `arguments` slot `Compiler::compile_function` decided, before layout: it depends on
    /// the code of the arrows nested in the function, which a replay does not compile.
    pub(in crate::compile) arguments_slot: Option<u16>,
    pub(in crate::compile) rewrite: Rewrite,
}

/// Where the sites a function's rewrites make start in the field-site and superinstruction tables.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RewriteStart {
    pub(in crate::compile) field_sites: u32,
    pub(in crate::compile) superinstructions: u32,
}

/// When a function's rewrites ran. A released function's record is made again by its replay,
/// so its load need only run them for the sites they add to the program's tables.
#[derive(Clone, Copy)]
pub(crate) enum Rewrite {
    /// The load ran them, starting at these cursors.
    Loaded(RewriteStart),
    /// The first replay runs them, and appends their sites to the program's tables
    /// (`ResidualProgram::rewrite_ranges`), in the room the load reserved for them.
    Deferred,
}

/// The rewrites a program's load left to its functions' first reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct RewriteRanges {
    /// Some kept record still awaits its rewrites, which its first read runs
    /// (`compile::settle_deferred_rewrite`). A program's chunks append only to such a program
    /// (`ResidualProgram::has_room_for`).
    pub(crate) kept_pending: bool,
    /// The functions whose rewrites wait for their first read, ascending. Each is kept
    /// unlowered and unrewritten, so its encoding says so (`binary::encode_program`) and its
    /// first read settles it; every other kept record was rewritten at load.
    pub(crate) deferred: Box<[u32]>,
    /// Per function id: where a replay or first read put its rewrites' sites, or that they
    /// stayed unrun; `Settled::UNSETTLED` before either.
    pub(crate) settled: std::cell::RefCell<Vec<Settled>>,
}

impl RewriteRanges {
    /// The ranges of a program whose functions `deferred` lists in any order.
    #[inline]
    pub(crate) fn new(kept_pending: bool, mut deferred: Vec<u32>) -> Self {
        deferred.sort_unstable();
        Self {
            kept_pending,
            deferred: deferred.into_boxed_slice(),
            settled: Default::default(),
        }
    }

    /// Whether function `id`'s rewrites wait for its first read.
    #[inline]
    pub(crate) fn defers(&self, id: usize) -> bool {
        self.deferred.binary_search(&(id as u32)).is_ok()
    }
}
