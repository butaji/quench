//! ProgramStore: per-program lane view tables.

use super::*;

/// The table itself is made on the program's first lane use: most programs a process restores
/// or loads never enter the lane, and a table zeroed for each of their functions cost a
/// restored process about 54 fresh pages (2,493 functions at 88 bytes). Its cells point into
/// `arena`, which holds the derived views in derivation order, so the table costs a pointer
/// per function: most functions never run (fastify's JSON route over HTTP, memory-first,
/// 2026-10-25: about 12,800 functions in its programs, whose 88-byte cells were 1.1 MB at
/// the peak).
#[derive(Default)]
pub(in crate::vm) struct LaneViews {
    pub(super) table: std::cell::OnceCell<LaneViewTable>,
    /// The derived views in chunks that never grow past their capacity, so a view's address is
    /// fixed while its program holds it. Each chunk holds as many as all earlier chunks together
    /// (`LANE_VIEW_FIRST_CHUNK` first), so a program's views take a few allocations with at
    /// most half of the arena unused, and lie together in the order the program derived them.
    pub(super) arena: std::cell::RefCell<Vec<Vec<crate::vm::engine_types::LaneView>>>,
}

/// The views a program's first arena chunk holds: most programs that enter the lane derive
/// a handful of views, which this keeps in one allocation of 704 bytes.
pub(super) const LANE_VIEW_FIRST_CHUNK: usize = 8;

/// A program's lane view cells, one per function slot its table can reach. A large table lies
/// on fresh zero pages, an empty cell being zero bits, so only the pages of functions that
/// derive a view become resident: each eval of first-inspector-code-load builds a program of
/// 31K functions whose top level alone derives a view, and kept a 250 KB table written whole.
pub(super) enum LaneViewTable {
    Boxed(Box<[LaneViewCell]>),
    Mapped {
        base: std::ptr::NonNull<LaneViewCell>,
        len: usize,
        bytes: usize,
    },
}

/// The smallest table that takes its own mapping, which costs two system calls.
pub(super) const MAPPED_LANE_VIEW_TABLE_BYTES: usize =
    4 * super::super::site_table::MAPPING_GRANULE_BYTES;

// An empty cell is zero bits, which a fresh mapping holds.
const _: () = assert!(
    // SAFETY: a cell is one pointer-sized `Option<NonNull>`, whose `None` this reads.
    unsafe { std::mem::transmute::<LaneViewCell, usize>(std::cell::OnceCell::new()) } == 0
);

impl LaneViewTable {
    pub(super) fn new(len: usize) -> Self {
        let bytes = len * size_of::<LaneViewCell>();
        if bytes < MAPPED_LANE_VIEW_TABLE_BYTES {
            return Self::Boxed((0..len).map(|_| std::cell::OnceCell::new()).collect());
        }
        let bytes = bytes.next_multiple_of(super::super::site_table::MAPPING_GRANULE_BYTES);
        let base = super::super::site_table::storage::map_zeroed(bytes).cast();
        Self::Mapped { base, len, bytes }
    }
}

impl std::ops::Deref for LaneViewTable {
    type Target = [LaneViewCell];

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &[LaneViewCell] {
        match self {
            Self::Boxed(cells) => cells,
            // SAFETY: the mapping holds `len` cells, zero bits being empty ones, for the table's
            // life.
            Self::Mapped { base, len, .. } => unsafe {
                std::slice::from_raw_parts(base.as_ptr(), *len)
            },
        }
    }
}

impl Drop for LaneViewTable {
    fn drop(&mut self) {
        if let Self::Mapped { base, bytes, .. } = *self {
            // SAFETY: the mapping came from `map_zeroed` with these bytes, and the table is its
            // only reader.
            unsafe { super::super::site_table::storage::unmap(base.cast(), bytes) };
        }
    }
}

/// One function's derived lane view, in its program's arena (`LaneViews::arena`).
pub(in crate::vm) type LaneViewCell =
    std::cell::OnceCell<std::ptr::NonNull<crate::vm::engine_types::LaneView>>;

/// The view a cell holds, if its function's was derived.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn derived_lane_view(cell: &LaneViewCell) -> Option<&crate::vm::engine_types::LaneView> {
    // SAFETY: a cell points into its table's arena (`LaneViews::store`), which outlives it.
    cell.get().map(|view| unsafe { view.as_ref() })
}

/// The inputs a lane view is derived from: one function's code, with its program's constants,
/// kind, typed key rule, field sites, and register masks (`live`, which only a loop tier reads).
pub struct LaneViewInput<'a, 's> {
    pub code: &'a crate::bytecode::Function,
    pub constants: &'a [Value],
    pub kind: crate::bytecode::ProgramKind,
    pub typed: bool,
    pub live: &'a dyn Fn() -> Option<&'s std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
    pub sites: &'a [crate::bytecode::FieldSite],
}

impl ProgramEntry {
    /// `function`'s lane view made from its `code` by `derive`, over this entry's constants, kind,
    /// key rule, field sites and register masks.
    pub(super) fn derive_lane_view<'s>(
        &'s self,
        function: u32,
        code: &crate::bytecode::Function,
        derive: impl FnOnce(LaneViewInput<'_, 's>) -> crate::vm::engine_types::LaneView,
    ) -> crate::vm::engine_types::LaneView {
        // Only a loop tier reads the masks; a collection derives them otherwise.
        let live = || self.residual.shared_register_root_masks(function);
        derive(LaneViewInput {
            code,
            constants: &self.constants,
            kind: self.residual.kind,
            typed: self.residual.key_rule == crate::bytecode::KeyRule::TypedValue,
            live: &live,
            sites: &self.residual.field_sites,
        })
    }
}

/// `function`'s view in its cell `view`, which `derive` makes from `code` if it has none yet.
pub(super) fn store_lane_view<'s>(
    entry: &'s ProgramEntry,
    function: u32,
    code: &crate::bytecode::Function,
    view: &LaneViewCell,
    derive: impl FnOnce(LaneViewInput<'_, 's>) -> crate::vm::engine_types::LaneView,
) -> *const crate::vm::engine_types::LaneView {
    view.get_or_init(|| {
        entry.residual.pin_tier0(function as usize);
        entry.views_in_lane.store(entry.derive_lane_view(function, code, derive))
    })
    .as_ptr()
}

impl LaneViews {
    /// Notifies every derived view that shape compaction invalidated its bindings.
    pub(super) fn invalidate_shape_bindings(&self, codes: &mut crate::vm::tier_machine::Codes) {
        for view in self.arena.borrow().iter().flatten() {
            view.invalidate_shape_bindings(codes);
        }
    }

    /// The table, one cell per function of `residual`. Its address is fixed once made, as
    /// the lane context's pointer to it requires.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of(&self, residual: &ResidualProgram) -> &[LaneViewCell] {
        self.table
            .get()
            .map_or_else(|| self.make_table(residual), |table| table)
    }

    #[cold]
    pub(super) fn make_table(&self, residual: &ResidualProgram) -> &[LaneViewCell] {
        self.table
            .get_or_init(|| LaneViewTable::new(residual.functions.capacity()))
    }

    /// `function`'s view if it has one, without making the table.
    pub(super) fn derived(&self, function: u32) -> Option<&crate::vm::engine_types::LaneView> {
        derived_lane_view(self.table.get()?.get(function as usize)?)
    }

    /// `view` moved into the arena, at an address fixed while the arena holds it.
    pub(super) fn store(
        &self,
        view: crate::vm::engine_types::LaneView,
    ) -> std::ptr::NonNull<crate::vm::engine_types::LaneView> {
        let mut arena = self.arena.borrow_mut();
        if arena
            .last()
            .is_none_or(|chunk| chunk.len() == chunk.capacity())
        {
            let held: usize = arena.iter().map(Vec::len).sum();
            arena.push(Vec::with_capacity(held.max(LANE_VIEW_FIRST_CHUNK)));
        }
        let chunk = arena.last_mut().expect("the arena has a chunk with room");
        chunk.push(view);

        std::ptr::NonNull::from(chunk.last().expect("the view just stored"))
    }
}
