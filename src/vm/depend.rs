//! Reactive facts: the one registry of what relies on a stable fact, shared by every binding time
//! (mix's residuals at build and load time, specialized cells at run time).
//!
//! A fact is a cell of a holder table (a global, a field, the table's shape or metatable). A holder
//! with dependents is `watched`; any write to a watched holder's string keys or metatable
//! (`Table::touch`) invalidates all its dependents and clears the list: O(dependents), and an
//! unwatched write pays one bit test. Invalidating re-points the dependent at its generic form:
//! - `Site`: an inline-cache site of a QuenchCode program reverts to the generic lookup;
//! - `Cell`: a cell specialized to a fact (`site::Fact`) reverts to its op's generic handler;
//! - `Rebind`: a residual function bound at `target.key` is replaced there by its generic version,
//!   so callers through that binding run the generic code with no per-use check.

use crate::heap::str::Str;
use crate::heap::Heap;
use crate::heap::table::Table;
use crate::value::{TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;
use crate::vm::code::{I, generic};
use crate::vm::site::Site;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dep {
    Site(*mut Site),
    Cell(*mut u64),
    Rebind { target: *mut Table, key: *mut Str, generic: Value },
}

impl Dep {
    /// Whether the dependent points into one of `ranges` (sorted, disjoint address ranges: code).
    pub fn in_code(self, ranges: &[(usize, usize)]) -> bool {
        let at = match self {
            Dep::Site(s) => s as usize,
            Dep::Cell(c) => c as usize,
            Dep::Rebind { .. } => return false,
        };
        let i = ranges.partition_point(|&(start, _)| start <= at);
        i > 0 && at < ranges[i - 1].1
    }
    /// Invalidates a cached site without heap access.
    pub fn invalidate_site(self) {
        let Dep::Site(s) = self else { return };
        // SAFETY: a site lives as long as its prototype; freed code drops these dependents.
        unsafe { (*s).forget() }
    }
    /// Re-points the dependent at its generic form.
    pub fn invalidate(self, heap: &mut Heap) {
        match self {
            Dep::Site(_) => self.invalidate_site(),
            // SAFETY: a cell lives as long as its prototype (as `Site`); a cached op's has a site.
            Dep::Cell(c) => unsafe {
                (*I(c).site()).forget();
                generic(c);
            },
            // SAFETY: a rebind's target is kept alive by its holder (`gc`); the key exists there.
            Dep::Rebind { target, key, generic } => unsafe { (*target).replace_str(heap, key, generic) },
        }
    }
}

impl Vm {
    /// `(depend! holder slot target key generic)`: the residual bound at `target.key` relies on
    /// `holder.slot` (a table and a string key); a write to `holder` rebinds `target.key` to
    /// `generic`.
    pub fn depend(&mut self, holder: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
        if !(holder.is(TAG_TABLE) && target.is(TAG_TABLE) && key.is(TAG_STR)) {
            return Err(self.error_msg("depend!: expected holder table, target table and string key"));
        }
        let dep = Dep::Rebind { target: target.as_ptr(), key: key.as_ptr(), generic };
        // SAFETY: a table value references a live table.
        unsafe { (*holder.as_ptr::<Table>()).watch(dep) };
        Ok(())
    }
}
