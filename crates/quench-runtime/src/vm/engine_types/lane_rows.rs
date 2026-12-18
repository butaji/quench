//! What a lane record runs, as data: its row's kind, written with its handler in one value
//! (`LaneRow`). A reader that asks what a record does queries its kind (`RowKind`), never its
//! handler's address: LLVM merges functions whose bodies are identical, so one address can stand
//! for several rows. The kinds sit in a column beside the records (`SpecializedRegion::kinds`), so a record
//! keeps its 32 bytes; a handler finds the column from the view's first record alone
//! (`record_kind`, `set_record_row`), through the header word just in front of it.

use super::*;

/// The name of a row: the combinator it is, packed with the const parameters of its instance
/// (`RowKind::of`, `row_images`). Two rows with one kind are one row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RowKind(pub u64);

impl RowKind {
    /// The kind of no row: a blank record's.
    pub const NONE: RowKind = RowKind(0);

    /// The kind of row `name` instantiated at `params` (FNV-1a over both), never `NONE`.
    pub const fn of(name: &str, params: &[u64]) -> RowKind {
        Self::of_bytes(name.as_bytes(), params)
    }

    /// The kind of the fn item `path` names (its last segment) instantiated at `params`.
    pub const fn of_path(path: &str, params: &[u64]) -> RowKind {
        Self::of_bytes(last_segment(path), params)
    }

    const fn of_bytes(name: &[u8], params: &[u64]) -> RowKind {
        RowKind(super::row_images::image_of(name, params).word())
    }

    /// The combinator this row is (`row_images`): what its record composes, as data.
    pub const fn image(self) -> quench_rows::RowImage {
        quench_rows::RowImage::of(self.0)
    }
}

/// The last segment of a path's text (`stringify!` of `a :: b :: f :: < X >` is `f`): the name of
/// the fn item a path names, however it is reached.
const fn last_segment(path: &str) -> &[u8] {
    let bytes = path.as_bytes();
    let mut end = 0;
    while end < bytes.len() && bytes[end] != b'<' {
        end += 1;
    }
    while end > 0 && (bytes[end - 1] == b' ' || bytes[end - 1] == b':') {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && bytes[start - 1] != b':' && bytes[start - 1] != b' ' {
        start -= 1;
    }
    bytes.split_at(end).0.split_at(start).1
}

/// A row as a record takes it: the handler the lane dispatches to and the kind that names it,
/// which only travel together. The one way to give a record a handler.
#[derive(Clone, Copy, Debug)]
pub struct LaneRow {
    handler: *const (),
    kind: RowKind,
}

// SAFETY: a row's handler is the address of code, which no thread writes.
unsafe impl Send for LaneRow {}
// SAFETY: as `Send`.
unsafe impl Sync for LaneRow {}

impl LaneRow {
    /// No row: a blank record's.
    pub const NONE: LaneRow = LaneRow {
        handler: std::ptr::null(),
        kind: RowKind::NONE,
    };

    /// Row `kind`, run by `handler`.
    #[inline]
    pub const fn new(handler: *const (), kind: RowKind) -> Self {
        Self { handler, kind }
    }

    #[inline]
    pub const fn handler(self) -> *const () {
        self.handler
    }

    #[inline]
    pub const fn kind(self) -> RowKind {
        self.kind
    }
}

/// A record while its view is derived, with its row's kind beside it. Its fields other than the
/// handler are written through `DerefMut`; its row only through `set_row`.
pub struct RecordDraft {
    record: LaneInstruction,
    kind: RowKind,
}

impl RecordDraft {
    #[inline]
    pub fn new(row: LaneRow, a: u16, b: u16, c: u16, operand: LaneOperand, mode: u64) -> Self {
        Self {
            record: LaneInstruction {
                handler: row.handler,
                a,
                b,
                c,
                call_link: std::cell::Cell::new(0),
                operand,
                mode,
            },
            kind: row.kind,
        }
    }

    /// A record that holds nothing.
    pub fn blank() -> Self {
        Self::new(LaneRow::NONE, 0, 0, 0, LaneOperand { jump: 0 }, 0)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn row(&self) -> LaneRow {
        LaneRow::new(self.record.handler, self.kind)
    }

    #[inline]
    pub fn kind(&self) -> RowKind {
        self.kind
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn set_row(&mut self, row: LaneRow) {
        self.record.handler = row.handler;
        self.kind = row.kind;
    }
}

crate::delegate_deref!(mut RecordDraft => LaneInstruction, record);

/// Only the first read and its forwarded method can determine a leaf plan.
const LEAF_PREFIX: usize = 2;
type LeafState = std::cell::Cell<Option<LeafReadClass>>;
/// Before the first record sit the leaf classification, the view's first feedback owner and the kind
/// pointer, then the feedback bytes.
const KIND_POINTER_BYTES: usize = size_of::<usize>();
const OWNER_BYTES: usize = size_of::<u32>();
const KIND_HEADER_BYTES: usize = size_of::<LeafState>() + OWNER_BYTES + KIND_POINTER_BYTES;

/// Sentinel owner word for regions built without operand feedback (`SpecializedRegion::new`).
const NO_FEEDBACK_OWNER: u32 = u32::MAX;

thread_local! {
    /// The next feedback owner this thread hands a view's records (`take_feedback_owners`).
    static NEXT_FEEDBACK_OWNER: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Hands out the owners of a new view's `count` records: the first owner, the records' owners following
/// it. Views of every function and program on the thread draw from one numbering, so no two sites share one.
fn take_feedback_owners(count: usize) -> u32 {
    let count = u32::try_from(count).expect("a view's records fit a u32");
    NEXT_FEEDBACK_OWNER.with(|next| {
        let first = next.get();
        let end = first
            .checked_add(count)
            .filter(|&end| end < NO_FEEDBACK_OWNER)
            .expect("feedback owners fit below NO_FEEDBACK_OWNER");
        next.set(end);
        first
    })
}

/// Writes a region's header in front of `first`: the leaf state, the owner word and the kinds'
/// pointer.
///
/// # Safety
///
/// `first` is the first of a region's `front` header records, and `kinds` is the start of the
/// region's boxed kinds; the header's bytes lie in the front records, which nothing else reads.
unsafe fn write_region_header(first: Ip, owners: u32, kinds: *const std::cell::Cell<RowKind>) {
    // SAFETY: the header's bytes lie in the front records, which nothing else reads.
    unsafe {
        leaf_state(first).write(LeafState::new(None));
        first
            .cast::<u8>()
            .cast_mut()
            .sub(KIND_POINTER_BYTES + OWNER_BYTES)
            .cast::<u32>()
            .write_unaligned(owners);
        first
            .cast::<*const std::cell::Cell<RowKind>>()
            .cast_mut()
            .sub(1)
            .write_unaligned(kinds);
    }
}

/// `base` must be the first record of a view allocated by `SpecializedRegion::new`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn leaf_state(base: Ip) -> *mut LeafState {
    const _: () = assert!(align_of::<LeafState>() == 1);
    // SAFETY: the front records reserve KIND_HEADER_BYTES before base.
    unsafe { base.cast_mut().byte_sub(KIND_HEADER_BYTES).cast() }
}

/// The size of one record, which the front of a view's records is counted in.
const RECORD_BYTES: usize = std::mem::size_of::<LaneInstruction>();

impl SpecializedRegion {
    /// The lane's prologue record: an empty instruction that the lane runs before the first one.
    pub fn fresh_prologue() -> std::cell::UnsafeCell<LaneInstruction> {
        std::cell::UnsafeCell::new(LaneInstruction::detached(
            std::ptr::null(),
            0,
            LaneOperand { imm: 0 },
            NO_CALL_LINK,
        ))
    }

    /// `drafts` as a view's records, with the kinds' header in front of them and, where `feedback`,
    /// one feedback byte per record (all zero) in front of that.
    pub fn new(drafts: Box<[RecordDraft]>, feedback: bool) -> Self {
        let feedback_bytes = if feedback { drafts.len() } else { 0 };
        let front = (KIND_HEADER_BYTES + feedback_bytes).div_ceil(RECORD_BYTES);
        let owners = if feedback && crate::jit_mode::tiers_allowed(crate::jit_mode::Tier::ANY) {
            take_feedback_owners(drafts.len())
        } else {
            NO_FEEDBACK_OWNER
        };
        let kinds: Box<[std::cell::Cell<RowKind>]> = drafts
            .iter()
            .map(|draft| std::cell::Cell::new(draft.kind))
            .collect();
        let blanks = std::iter::repeat_with(|| RecordDraft::blank().record).take(front);
        let cells: Box<[std::cell::UnsafeCell<LaneInstruction>]> = blanks
            .chain(Vec::from(drafts).into_iter().map(|draft| draft.record))
            .map(std::cell::UnsafeCell::new)
            .collect();
        // SAFETY: `front` records lie before the end of `cells`; the pointer keeps the whole
        // allocation's provenance, which the bytes in front of it need, and the boxed records
        // never move.
        let first =
            unsafe { std::cell::UnsafeCell::raw_get(cells.as_ptr().add(front)).cast_const() };
        // SAFETY: `first` is the first of the `front` header records, and `kinds` is the boxed
        // kinds' start, which never moves.
        unsafe { write_region_header(first, owners, kinds.as_ptr()) };
        Self {
            cells,
            front,
            first,
            feedback,
            kinds,
        }
    }

    /// The operand facts of a site, when this region collects them.
    #[inline]
    pub fn operands(&self, pc: usize) -> Option<&std::cell::Cell<OperandKinds>> {
        if !self.feedback {
            return None;
        }
        self.get(pc)?;
        // SAFETY: this region owns a feedback byte for every PC.
        Some(unsafe { Self::operand_cell(self.first, pc) })
    }

    /// Reads the owner word stored in the header before `base`.
    ///
    /// # Safety
    /// `base` is the first record of a view allocated by `SpecializedRegion::new`.
    #[inline]
    pub unsafe fn owner_word(base: Ip) -> u32 {
        // SAFETY: the view's owner word lies in the front records, which nothing else writes.
        unsafe {
            base.cast::<u8>()
                .sub(KIND_POINTER_BYTES + OWNER_BYTES)
                .cast::<u32>()
                .read_unaligned()
        }
    }

    /// Whether the view whose first record is `base` allocated operand feedback bytes.
    ///
    /// # Safety
    /// `base` is the first record of a view allocated by `SpecializedRegion::new`.
    #[inline]
    pub unsafe fn has_feedback_at(base: Ip) -> bool {
        // SAFETY: caller guarantees `base` is a SpecializedRegion's first record.
        unsafe { Self::owner_word(base) != NO_FEEDBACK_OWNER }
    }

    /// The feedback owner of the record at `pc` in the view whose first record is `base`: the view's first owner
    /// plus `pc`, its feedback byte's index in the thread's numbering. Subscribers and retirers both name a site by it.
    ///
    /// # Safety
    /// `base` is the first record of a view allocated by `SpecializedRegion::new` with feedback, and `pc` one of its records.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn site_owner(base: Ip, pc: usize) -> u32 {
        // SAFETY: caller guarantees `base` has feedback allocated.
        unsafe { Self::owner_word(base) + pc as u32 }
    }

    /// # Safety
    /// `base` is the region's first record, with feedback allocated for `pc`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn operand_cell<'a>(base: Ip, pc: usize) -> &'a std::cell::Cell<OperandKinds> {
        // SAFETY: the feedback column runs backwards immediately before the header.
        unsafe {
            &*base
                .cast::<std::cell::Cell<OperandKinds>>()
                .sub(KIND_HEADER_BYTES + pc + 1)
        }
    }

    /// Whether the records hold feedback bytes.
    #[inline]
    pub fn has_feedback(&self) -> bool {
        self.feedback
    }

    /// The row the record at `pc` runs.
    #[inline]
    pub fn row(&self, pc: usize) -> LaneRow {
        // SAFETY: the lane runs on the view's thread; no reference to a handler field is live.
        LaneRow::new(unsafe { (*self[pc].get()).handler }, self.kinds[pc].get())
    }

    /// The kind of the row the record at `pc` runs.
    #[inline]
    pub fn kind(&self, pc: usize) -> RowKind {
        self.kinds[pc].get()
    }

    /// Gives the record at `pc` row `row` (`rewrite::region`).
    #[inline]
    pub(in crate::vm) fn set_row(&self, pc: usize, row: LaneRow) {
        let ip = self[pc].get();
        // SAFETY: the index belongs to this view and the lane owns the handler.
        unsafe { set_record_row(self.first, ip, row) };
    }

    /// All closures of a body share its read plan, including an ineligible result.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn leaf_class(&self, classify: impl FnOnce() -> LeafReadClass) -> LeafReadClass {
        // SAFETY: the header cell lives with the records, on their owning thread.
        let state = unsafe { &*leaf_state(self.first) };
        state.get().unwrap_or_else(|| {
            let class = classify();
            state.set(Some(class));
            class
        })
    }
}

/// The kind cell of the record at `ip` of the view whose first record is `base`.
///
/// # Safety
/// `ip` is a record of the view whose records start at `base` (`SpecializedRegion::new`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn kind_cell<'a>(base: Ip, ip: Ip) -> &'a std::cell::Cell<RowKind> {
    // SAFETY: the function's contract: `SpecializedRegion::new` wrote the header in front of `base`.
    unsafe {
        let kinds = base
            .cast::<*const std::cell::Cell<RowKind>>()
            .sub(1)
            .read_unaligned();
        &*kinds.add(ip.offset_from(base) as usize)
    }
}

/// The kind of the row the record at `ip` runs, in the view whose first record is `base`.
///
/// # Safety
/// As `kind_cell`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn record_kind(base: Ip, ip: Ip) -> RowKind {
    // SAFETY: the function's contract.
    unsafe { kind_cell(base, ip) }.get()
}

/// The row the record at `ip` runs, in the view whose first record is `base`.
///
/// # Safety
/// As `kind_cell`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn record_row(base: Ip, ip: Ip) -> LaneRow {
    // SAFETY: the function's contract.
    unsafe { LaneRow::new((*ip).handler, record_kind(base, ip)) }
}

/// Gives the record at `ip`, in the view whose first record is `base`, row `row`.
///
/// # Safety
/// As `kind_cell`; the lane runs on the view's thread and no reference to the record's handler
/// field is live.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm) unsafe fn set_record_row(base: Ip, ip: Ip, row: LaneRow) {
    // SAFETY: the function's contract.
    unsafe {
        (*ip.cast_mut()).handler = row.handler;
        kind_cell(base, ip).set(row.kind);
        if ip.offset_from_unsigned(base) < LEAF_PREFIX {
            (*leaf_state(base)).set(None);
        }
    }
}
