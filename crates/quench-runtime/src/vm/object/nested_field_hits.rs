//! A field site's read where every step hits an entry that runs no guest code, shared by the
//! interpreter's field read (`Vm::resolve_field`) and the lane's nested record.
use super::*;
use crate::bytecode::FieldSite;

impl Vm {
    /// Whether no step of `site` reads `name` or (past an array's or a string's own) `length`,
    /// which may prepare a function's lazy own info first (`Vm::reads_function_info`).
    pub fn field_site_runs_no_guest(&self, site: &FieldSite) -> bool {
        !self.reads_function_info(site.first.0)
            && site
                .second
                .is_none_or(|(atom, _)| atom == self.atom.length || !self.reads_function_info(atom))
    }

    /// The value of `site` read from `base` where each step hits an entry that runs no guest
    /// code: the first step through `hint` (an entry a caller keeps for the receiver shape it
    /// last met), else its site's entries (`field_step_entry_hit`), whose own entry `rehint`
    /// receives; the second through its primary own entry, the stub cache or its polymorphic
    /// entries, an array's or a string's own `length`, or a plain read the shapes alone decide
    /// (`plain_named_get`). `None` leaves the read to the general
    /// one. The site runs no guest code (`field_site_runs_no_guest`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn nested_field_without_guest(
        &mut self,
        p: &ResidualProgram,
        site: &FieldSite,
        base: Value,
        hint: FieldCache,
        rehint: impl FnOnce(FieldCache),
    ) -> Option<Value> {
        let first = match self.record_field_entry_hit(hint, base) {
            Some(value) => value,
            None => self
                .field_step_entry_hit(p, base, site.first, rehint)
                .or_else(|| self.plain_step_filling(p, base, site.first))?,
        };
        match site.second {
            None => Some(first),
            Some((atom, _)) if atom == self.atom.length => self.own_length(first),
            Some((atom, cache)) => self
                .primary_own_field_hit(p, first, cache)
                .or_else(|| self.megamorphic_field_hit(p, first, atom, cache))
                // A read no entry holds (an absent key, a shape the site has not met) that the
                // shapes alone decide.
                .or_else(|| self.plain_step_filling(p, first, (atom, cache))),
        }
    }

    /// A step no entry holds that the shapes alone decide (`plain_named_get`), read through its
    /// site's cache ladder (`get_field_cached`), which records the entry the next read hits: an
    /// answer that left the site cold would take this lookup on every read. Runs no guest code,
    /// as `plain_named_get` found a data property or none. Out of line: a miss.
    #[cold]
    #[inline(never)]
    fn plain_step_filling(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        (atom, cache): (Atom, u16),
    ) -> Option<Value> {
        self.plain_named_get(object, atom)?;
        self.get_field_cached(p, object, atom, cache).ok()
    }

    /// One step's value through its site's primary own entry, else the stub cache's and the
    /// polymorphic ones (`megamorphic_field_entry_hit`); the own entry that answered goes to
    /// `rehint`. Out of line, so a hinted probe keeps its registers.
    #[inline(never)]
    fn field_step_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        (atom, cache): (Atom, u16),
        rehint: impl FnOnce(FieldCache),
    ) -> Option<Value> {
        if let Some(value) = self.primary_own_field_hit(p, object, cache) {
            rehint(self.field_cache_entry(cache));
            return Some(value);
        }
        let (value, hit) = self.megamorphic_field_entry_hit(p, object, atom, cache)?;
        if let Some(entry) = hit.hint() {
            rehint(entry);
        }
        Some(value)
    }

    /// The own `length` of an array or a string, which no prototype shadows.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn own_length(&self, object: Value) -> Option<Value> {
        // The staged row answers either by the value's tag; a form it leaves is read through the
        // string's units, or the array's record.
        self.direct_array_or_string_length(object)
            .or_else(|| match self.heap_reads().string(object) {
                Some(text) => Some(Value::length(text.len())),
                // The row already missed this array, so only the general read can answer.
                None => self.own_array_length(object).map(Value::length),
            })
    }
}
