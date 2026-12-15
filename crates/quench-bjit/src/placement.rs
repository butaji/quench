//! Projections of one immutable stencil layout.
use super::*;

impl Layout<'_> {
    pub fn code_len(&self) -> usize {
        self.len
    }

    pub fn starts(&self) -> &[usize] {
        &self.hot
    }

    /// Reuse the offset vector when handing the placed rows to the caller.
    pub fn into_starts(mut self, base: usize) -> Vec<usize> {
        for start in &mut self.hot {
            *start += base;
        }
        self.hot
    }

    /// Copy the hot and cold parts and patch their holes and exits.
    ///
    /// # Safety
    /// `out` must be writable for `code_len()` bytes and disjoint from the source rows.
    pub unsafe fn copy_patch(&self, out: *mut u8, exit: impl Fn(usize, u32) -> usize) {
        for (k, row) in self.rows.iter().enumerate() {
            // SAFETY: the layout borrows precisely these rows, and the caller supplies its full extent.
            unsafe {
                copy_parts(self, row.stencil, k, out);
                patch_immediates(self, k, out);
                patch_relocations(self, k, out, &exit);
            }
        }
    }

    /// Value holes named by the loader, in their final positions after dropping adjacent jumps.
    pub fn symbolic_fields(&self, symbolic: impl Fn(usize, u32) -> bool) -> Vec<SymbolicField> {
        let mut fields = Vec::new();
        for (k, row) in self.rows.iter().enumerate() {
            let relocs = row.stencil.relocs.iter();
            for r in relocs.filter(|r| {
                !class::is_successor(r.class)
                    && self.kept(k, r.offset as usize)
                    && symbolic(k, r.index)
            }) {
                fields.push(SymbolicField {
                    row: k,
                    hole: r.index,
                    offset: self.address(k, r.offset as usize),
                    class: if r.class == class::CALL26 {
                        BRANCH26
                    } else {
                        r.class
                    },
                    addend: r.addend,
                });
            }
        }
        fields
    }
}

/// Copy rows when no other projection needs the layout.
///
/// # Safety
/// `out` must satisfy [Layout::copy_patch].
pub unsafe fn copy_patch(
    rows: &[Row],
    out: *mut u8,
    exit: impl Fn(usize, u32) -> usize,
) -> (usize, Vec<usize>) {
    let layout = layout(rows);
    // SAFETY: required of the caller.
    unsafe { layout.copy_patch(out, exit) };
    (layout.len, layout.hot)
}

pub fn placement(rows: &[Row]) -> (usize, Vec<usize>) {
    let layout = layout(rows);
    (layout.len, layout.hot)
}

pub fn symbolic_fields(rows: &[Row], symbolic: impl Fn(usize, u32) -> bool) -> Vec<SymbolicField> {
    layout(rows).symbolic_fields(symbolic)
}
