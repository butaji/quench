//! The arrays a region's loops index in place (`LoopArray`), whose views each loop's
//! entering edge proves once (`Lowering::hoist_arrays`).

use super::super::facts::TypedAccess;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// An array base a local loop indexes and never redefines: its loop's entry proves the
/// array's view once, writable where the loop stores through it, and only the element
/// store's general path, which may grow the backing, loads the view again.
#[derive(Clone, Copy)]
pub(crate) struct LoopArray {
    pub(crate) header: usize,
    pub(crate) back: usize,
    pub(crate) source: ArraySource,
    /// Whether the array's elements are viewed as a dense array's or a typed array's.
    pub(crate) views: ElementViews,
    pub(crate) writable: bool,
}

/// Where a loop's array comes from: a register the loop never writes, a capture read the
/// loop's entry hoisted (`hoisted_reads`), whose register the body may reuse, or a field read an
/// OSR region answers from its entry record (`entry_fields`), the value the loop never stores.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ArraySource {
    Register(Register),
    Capture(usize),
    Field(usize),
}

/// The source whose value `register` holds at `pc` by a copy earlier in its block (`Move`,
/// the copy not written again before `pc`) or by a hoisted capture read (`captured`), else
/// `register` itself: an access through a copy of a loop's array indexes the array the loop
/// hoisted. A field read the entry record answers (`held`) is that field's source.
fn copied_from(
    instructions: &[WideInstruction],
    leader: impl Fn(usize) -> bool,
    captured: impl Fn(usize) -> bool,
    held: impl Fn(usize) -> bool,
    pc: usize,
    register: Register,
) -> ArraySource {
    let mut at = pc;
    while at > 0 && !leader(at) {
        at -= 1;
        let instruction = instructions[at];
        if instruction
            .written_registers()
            .any(|written| written == register)
        {
            return write_source(instruction, at, register, &captured, &held);
        }
    }
    ArraySource::Register(register)
}

/// The source of the write of `register` by `instruction` at `at`: a move's source register, a hoisted capture
/// read, a field the entry record answers, else the register itself.
// HAND-WRITTEN [Operation LoadCapture; Operation Move; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn write_source(
    instruction: WideInstruction,
    at: usize,
    register: Register,
    captured: &impl Fn(usize) -> bool,
    held: &impl Fn(usize) -> bool,
) -> ArraySource {
    match instruction.op() {
        _ if matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::Move { .. })
        ) =>
        {
            ArraySource::Register(instruction.register_b())
        }
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) && captured(at) =>
        {
            ArraySource::Capture(at)
        }
        _ if held(at) => ArraySource::Field(at),
        _ => ArraySource::Register(register),
    }
}

/// A loop's array source at `pc`: a register the loop does not redefine, or a hoisted capture
/// read (`captured`) of a typed array when compiled (`typed_capture`).
fn array_source(
    unit: &super::super::lane_unit::Unit,
    leaders: &quench_runtime::dataflow::BitSet,
    written: &BTreeSet<Register>,
    (captured, held): (impl Fn(usize) -> bool, impl Fn(usize) -> bool),
    typed_capture: impl Fn(u16) -> bool,
    pc: usize,
    base: Register,
) -> Option<ArraySource> {
    // The loop's sole entering edge proves the view of any base its body does not
    // redefine, an inlined frame's argument as well as the caller's own register.
    match copied_from(
        &unit.instructions,
        |at| leaders.contains(at),
        captured,
        held,
        pc,
        base,
    ) {
        ArraySource::Register(register) => {
            (!written.contains(&register)).then_some(ArraySource::Register(register))
        }
        ArraySource::Field(read) => Some(ArraySource::Field(read)),
        ArraySource::Capture(read) => typed_capture(
            quench_runtime::bytecode::ImmediateLayout::capture_slot(unit.instructions[read].imm()),
        )
        .then_some(ArraySource::Capture(read)),
    }
}

/// Each loop's array bases, by the source (`array_source`) the loop does not redefine. A
/// register's array has the region's `views`; a capture's, a typed array's. A source a lowered
/// loop around another proves too is proved there alone: its view is proved once for the whole nest,
/// where the base is invariant (`loops` hold only native operations, which cannot change a view).
/// The receiver of an append (`push`) is a writable view too, where the region's arrays are dense:
/// the append stores within the view's room (`Lowering::hoisted_push`). A search's receiver
/// (`includes`, `indexOf`) is a read-only view, scanned in place (`Lowering::element_search`).
pub(crate) fn loop_arrays(
    unit: &super::super::lane_unit::Unit,
    loops: &[(usize, usize)],
    leaders: &quench_runtime::dataflow::BitSet,
    captured: impl Fn(usize, usize) -> bool,
    held: impl Fn(usize) -> bool,
    views: ElementViews,
    typed_kinds: &[(Register, quench_runtime::tier_surface::TypedArrayKind)],
    typed_captures: &[u16],
    intrinsics: &super::native_calls::Intrinsics,
    lowered: impl Fn(usize) -> bool,
) -> Vec<LoopArray> {
    let mut arrays = Vec::new();
    for &(header, back) in loops {
        let body = &unit.instructions[header..=back];
        let written: BTreeSet<Register> = body
            .iter()
            .flat_map(|candidate| writes(*candidate))
            .collect();
        let first = arrays.len();
        for (pc, instruction) in (header..).zip(body) {
            let Some((base, stores)) = array_access(intrinsics, pc, *instruction) else {
                continue;
            };
            // The kind the array held at entry is keyed by the instruction's operand register and,
            // where the access reads a copy, by the register it resolves to.
            let resolved = base.and_then(|base| {
                array_source(
                    unit,
                    leaders,
                    &written,
                    (|at| captured(header, at), &held),
                    |slot| typed_captures.contains(&slot),
                    pc,
                    base,
                )
            });
            let Some(source) = resolved else { continue };
            let kind_of = |register: Register| {
                typed_kinds
                    .iter()
                    .find(|(own, _)| *own == register)
                    .map(|(_, kind)| *kind)
            };
            let kind = match source {
                ArraySource::Register(register) => base
                    .filter(|base| !written.contains(base))
                    .and_then(kind_of)
                    .or_else(|| kind_of(register)),
                ArraySource::Capture(_) | ArraySource::Field(_) => None,
            };
            if !view_admits(views, intrinsics, pc, source) {
                continue;
            }
            match arrays[first..]
                .iter_mut()
                .find(|array: &&mut LoopArray| array.source == source)
            {
                Some(array) => array.writable |= stores,
                None => admit_array(&mut arrays, (header, back), (source, kind), (views, stores)),
            }
        }
    }
    arrays
        .iter()
        .copied()
        .filter(|inner| !enclosed(&arrays, inner, &lowered))
        .collect()
}

/// The base register an instruction of a loop accesses as an array, and whether it stores it: an element read or write,
/// or an append or search of an intrinsic. `None` where the instruction accesses no array.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn array_access(
    intrinsics: &super::native_calls::Intrinsics,
    pc: usize,
    instruction: WideInstruction,
) -> Option<(Option<Register>, bool)> {
    match instruction.op() {
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::ElementRead { .. })
        ) =>
        {
            Some((instruction.operand_b().register_index(), false))
        }
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::ElementWrite { .. })
        ) =>
        {
            Some((Some(instruction.register_b()), true))
        }
        _ if super::native_calls::appends(intrinsics, pc) => {
            Some((Some(instruction.register_c()), true))
        }
        _ if super::native_calls::searches(intrinsics, pc) => {
            Some((Some(instruction.register_c()), false))
        }
        _ => None,
    }
}

/// Whether the access at `pc` to `source` admits the region's `views`: a double region reads boxed elements of no capture
/// (its raw NaN could carry a hole's bits, `heap::DOUBLE_LEN`), and an append's or search's array is a dense register's
/// (the view of any other kind leaves it to its helper; a search's scan reads the words a dense view holds).
fn view_admits(
    views: ElementViews,
    intrinsics: &super::native_calls::Intrinsics,
    pc: usize,
    source: ArraySource,
) -> bool {
    let capture = matches!(source, ArraySource::Capture(_));
    if views == ElementViews::Double && capture {
        return false;
    }
    if super::native_calls::appends(intrinsics, pc) && (views != ElementViews::Dense || capture) {
        return false;
    }
    if super::native_calls::searches(intrinsics, pc) && (views != ElementViews::Dense || capture) {
        return false;
    }
    true
}

/// Admits a new hoisted array of `source` into `arrays` for the loop `(header, back)`. The kind the array held at entry is
/// the arm its accesses keep; an array the observation saw no kind for takes the region's `views`.
fn admit_array(
    arrays: &mut Vec<LoopArray>,
    (header, back): (usize, usize),
    (source, kind): (
        ArraySource,
        Option<quench_runtime::tier_surface::TypedArrayKind>,
    ),
    (views, stores): (ElementViews, bool),
) {
    let views = match source {
        ArraySource::Capture(_) => ElementViews::Typed(None),
        ArraySource::Register(_) | ArraySource::Field(_) => {
            kind.map_or(views, |kind| ElementViews::Typed(Some(kind)))
        }
    };
    arrays.push(LoopArray {
        header,
        back,
        source,
        views,
        writable: stores,
    });
}

/// Whether a loop of `arrays` that is `lowered` and encloses `inner`'s proves its source too.
fn enclosed(arrays: &[LoopArray], inner: &LoopArray, lowered: &impl Fn(usize) -> bool) -> bool {
    arrays.iter().any(|outer| {
        outer.source == inner.source
            && outer.header < inner.header
            && inner.back <= outer.back
            && lowered(outer.header)
            && lowered(outer.back)
    })
}

impl Lowering<'_, '_> {
    /// The hoisted array `register` names at `pc` (`copied_from`, `resolved_base`), of the loop
    /// around `pc` that proved it (the outermost lowered one: `loop_arrays`), if any.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn loop_array(&self, pc: usize, register: Option<Register>) -> Option<LoopArray> {
        let source = copied_from(
            &self.inputs.unit.instructions,
            |at| self.analysis.blocks[at].is_some(),
            |at| {
                self.hoists
                    .hoisted
                    .get(&at)
                    .is_some_and(|read| read.representation == Representation::Tagged)
                    && matches!(
                        crate::compiled::performed(self.inputs.unit.instructions[at]),
                        Some(quench_runtime::staged::Operation::LoadCapture { .. })
                    )
            },
            |at| self.held_field(at),
            pc,
            register?,
        );
        self.loops
            .loop_arrays
            .iter()
            .copied()
            .filter(|array| array.source == source && (array.header..=array.back).contains(&pc))
            .min_by_key(|array| array.back - array.header)
    }
}

impl Lowering<'_, '_> {
    /// Whether the element access at `pc` goes through a hoisted view (`element_read`,
    /// `dense_element_write`), whose miss leaves the body, so nothing runs between the access
    /// and its next instruction.
    // HAND-WRITTEN [Operation ElementRead; Operation ElementWrite; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn hoisted_access(&self, pc: usize) -> bool {
        let instruction = self.inputs.unit.instructions[pc];
        let base = match instruction.op().class() {
            _ if matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::ElementRead { .. })
            ) =>
            {
                instruction.operand_b().register_index()
            }
            _ if matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::ElementWrite { .. })
            ) =>
            {
                Some(instruction.register_b())
            }
            _ => None,
        };
        self.loop_array(pc, base).is_some()
    }
}

impl Lowering<'_, '_> {
    /// What the access at `pc` does through a hoisted typed view (`Model::typed`): a `length` read of a
    /// register's typed array, which `length_read` answers from the view, or an element store through a
    /// typed or double view, which the held view writes or leaves at its miss (`element_write`). Any
    /// other access, or one through a view that is not hoisted, is `None`.
    // HAND-WRITTEN [Operation ElementWrite; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn typed_access(&self, pc: usize) -> Option<TypedAccess> {
        let instruction = self.inputs.unit.instructions[pc];
        let (base, access) = match crate::compiled::performed(instruction) {
            Some(quench_runtime::staged::Operation::ElementWrite { .. })
                if !instruction.returns_from_frame() =>
            {
                (Some(instruction.register_b()), TypedAccess::Store)
            }
            _ if crate::compiled::reads_length(self.inputs.program, instruction) => {
                match instruction.field_lookup() {
                    Some(FieldLookup::Atom { base, .. }) => {
                        (base.register_index(), TypedAccess::Length)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let array = self.loop_array(pc, base)?;
        let typed = match access {
            TypedAccess::Length => {
                matches!(array.views, ElementViews::Typed(_))
                    && matches!(array.source, ArraySource::Register(_))
            }
            TypedAccess::Store if array.writable && array.views == ElementViews::Dense => {
                return Some(TypedAccess::DenseStore);
            }
            TypedAccess::Store => {
                matches!(array.views, ElementViews::Typed(_) | ElementViews::Double)
                    && array.writable
            }
            TypedAccess::DenseStore => false,
        };
        typed.then_some(access)
    }
}

impl Lowering<'_, '_> {
    /// Whether the read at `pc` is a field read the loop's entry record answers (`field_read`'s held read), where the
    /// region's arrays are typed arrays: a string or record array read through a field keeps its rows.
    // HAND-WRITTEN [Operation GetField]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn held_field(&self, pc: usize) -> bool {
        matches!(self.analysis.views, ElementViews::Typed(Some(_)))
            && self
                .inputs
                .entry_fields
                .get(pc)
                .copied()
                .flatten()
                .is_some()
            && matches!(
                crate::compiled::performed(self.inputs.unit.instructions[pc]),
                Some(quench_runtime::staged::Operation::GetField { .. })
            )
    }

    /// The payload's typed view records (`JsStepHead::typed_view_directory`), which a view proof reads.
    pub(crate) fn typed_records(
        &mut self,
    ) -> quench_runtime::staged::typed_view::TypedRecords<ir::Value> {
        let mut word =
            |offset| emit_js_payload_word(&mut self.builder, self.values.payload, offset);
        quench_runtime::staged::typed_view::TypedRecords {
            directory: word(std::mem::offset_of!(
                JsStepDispatch,
                head.typed_view_directory
            )),
            pages: word(std::mem::offset_of!(JsStepDispatch, head.typed_view_pages)),
            relocations: word(std::mem::offset_of!(
                JsStepDispatch,
                head.buffer_relocations
            )),
        }
    }
}
