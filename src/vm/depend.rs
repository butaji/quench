//! Reactive facts: the one registry of what relies on a stable fact, shared by every binding time
//! (mix's residuals at build and load time, specialized cells at run time).
//!
//! A fact is a cell of a holder table (a global, a field, the table's shape or metatable). A holder
//! with dependents is `watched`. String writes retire readers of that slot and table-wide
//! readers. Metatable changes retire all readers. An unwatched write pays one bit test.
//! Invalidating re-points the dependent at its generic form:
//! - `Site`: an inline-cache site of a QuenchCode program reverts to the generic lookup;
//! - `Cell`: a cell specialized to a fact (`site::Fact`) reverts to its op's generic handler;
//! - `Rebind`: a residual function bound at `target.key` is replaced there by its generic version,
//!   so callers through that binding run the generic code with no per-use check.
//!
//! ```compile_fail
//! use ql::vm::depend::Dep;
//! let forged = Dep::Site(1usize as *mut ql::vm::site::Site);
//! forged.invalidate_site();
//! ```

use crate::heap::shape::Shapes;
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::value::{TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;
use crate::vm::code::{I, generic};
use crate::vm::site::Site;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dep {
    Site(*mut Site),
    Cell(*mut u64),
    Rebind { target: *mut Table, key: *mut Str, generic: Value, slot: Value },
}

impl Dep {
    /// Only explicit string readers can survive a write to a different field.
    pub(crate) fn reads(self, field: Value) -> bool {
        !matches!(self, Dep::Rebind { slot, .. } if !slot.is_nil() && slot != field)
    }

    /// Whether the dependent points into one of `ranges` (sorted, disjoint address ranges: code).
    pub(crate) fn in_code(self, ranges: &[(usize, usize)]) -> bool {
        let at = match self {
            Dep::Site(s) => s as usize,
            Dep::Cell(c) => c as usize,
            Dep::Rebind { .. } => return false,
        };
        let i = ranges.partition_point(|&(start, _)| start <= at);
        i > 0 && at < ranges[i - 1].1
    }
    /// Invalidates a cached site without heap access.
    pub(crate) fn invalidate_site(self) {
        let Dep::Site(s) = self else { return };
        // SAFETY: a site lives as long as its prototype; freed code drops these dependents.
        unsafe { (*s).forget() }
    }
    /// Re-points the dependent at its generic form.
    pub(crate) fn invalidate(self, shapes: &mut Shapes) {
        match self {
            Dep::Site(_) => self.invalidate_site(),
            // SAFETY: a cell lives as long as its prototype (as `Site`); a cached op's has a site.
            Dep::Cell(c) => unsafe {
                (*I(c).site()).forget();
                generic(c);
            },
            // SAFETY: a rebind's target is kept alive by its holder (`gc`); the key exists there.
            Dep::Rebind { target, key, generic, .. } => unsafe { (*target).replace_str(shapes, key, generic) },
        }
    }
}

impl Vm {
    /// A table-wide dependency on the holder's string keys and metatable.
    #[cfg(test)]
    pub(crate) fn depend(&mut self, holder: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
        // SAFETY: in-crate callers pass live Values owned by this VM.
        unsafe { self.depend_unchecked(holder, target, key, generic) }
    }

    /// Installs a broad dependency from raw Values.
    ///
    /// # Safety
    /// `holder` and `target` must be live table Values owned by this VM, `key` a live string Value
    /// owned by this VM, and `generic` any live Value owned by this VM.
    pub unsafe fn depend_unchecked(&mut self, holder: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
        unsafe { self.depend_slot_unchecked(holder, Value::NIL, target, key, generic) }
    }

    /// Registers a dependency on a particular holder slot when `slot` is a string. Other values
    /// retain the conservative table-wide behavior for compatibility with broad dependencies.
    pub(crate) fn depend_slot(&mut self, holder: Value, slot: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
        // SAFETY: in-crate callers pass live Values owned by this VM.
        unsafe { self.depend_slot_unchecked(holder, slot, target, key, generic) }
    }

    /// Installs a slot-specific dependency from raw Values.
    ///
    /// # Safety
    /// `holder` and `target` must be live table Values owned by this VM, `key` a live string Value
    /// owned by this VM, and `generic` any live Value owned by this VM. A non-nil `slot` must be a
    /// live string Value owned by this VM.
    pub unsafe fn depend_slot_unchecked(&mut self, holder: Value, slot: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
        if !(holder.is(TAG_TABLE) && target.is(TAG_TABLE) && key.is(TAG_STR)) {
            return Err(self.error_msg("depend!: expected holder table, target table and string key"));
        }
        let slot = if slot.is(TAG_STR) { slot } else { Value::NIL };
        let dep = Dep::Rebind { target: target.as_ptr(), key: key.as_ptr(), generic, slot };
        // SAFETY: a table value references a live table.
        unsafe { (*holder.as_ptr::<Table>()).watch(dep) };
        Ok(())
    }
}
