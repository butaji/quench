use super::*;

/// Whether `instruction` stores to a depth-0 capture and nothing else (`general_capture::lower_capture`'s
/// conditions): it completes no activation, sets no `this`, and is no numeric local's update.
pub(super) fn own_capture_store(instruction: WideInstruction) -> bool {
    instruction.capture_depth() == 0
        && !instruction.returns_from_frame()
        && !instruction.writes_current_this()
        && instruction.numeric_local_target().is_none()
}

/// The row of a depth-0 capture access `heap` over `result` and `value`: a read, or a store, which the row
/// makes where the run's slots admit every direct store (the stores bit of the window's `CONTEXT_BODY` word). Where they do not, the slot
/// holds a marker (a loop's snapshot of a stored slot) or the binding is a root one (a global `var`'s shared
/// slot, which the activation's dense view omits), a body has the interpreter's step behind the row
/// (`Step::Fast`) and a loop region leaves into it.
pub(super) fn capture_arm(
    facts: Facts,
    heap: Heap,
    result: Option<Register>,
    value: Option<Source>,
) -> Decoded {
    match facts {
        Facts::Site => Decoded {
            a: value,
            ..Decoded::step(Step::Fast(heap), result)
        },
        Facts::Entry { .. } => Decoded::heap(heap, result, value, None),
    }
}

/// The row of a depth-0 capture read: the activation's slots, which a region that makes calls
/// reads live (`osr_lane::bind_captures`), as the interpreter's `lane_load_capture` does.
pub(super) fn capture_load_row(facts: Facts, instruction: WideInstruction) -> Option<Decoded> {
    (instruction.capture_depth() == 0).then(|| {
        capture_arm(
            facts,
            Heap::Capture(instruction.capture_slot()),
            Some(instruction.result_register()),
            None,
        )
    })
}

/// The row of a depth-0 capture store.
pub(super) fn capture_store_row(facts: Facts, instruction: WideInstruction) -> Option<Decoded> {
    own_capture_store(instruction).then(|| {
        capture_arm(
            facts,
            Heap::CaptureSet(instruction.capture_slot()),
            None,
            Some(Source::Register(instruction.register_a())),
        )
    })
}

/// The row of an element read.
pub(super) fn index_read_row(
    region: &LoopRegion,
    facts: Facts,
    instruction: WideInstruction,
) -> Option<Decoded> {
    if instruction.returns_from_frame() {
        return None;
    }
    let base = instruction.operand_b().register_index()?;
    let index = source(
        &|index| region.number_constant(index),
        instruction.operand_c(),
    )
    .ok()?;
    let (heap, hole) = element_heap(region, facts, base, (Heap::Index, Heap::TypedIndex));
    let row = Decoded::heap(
        heap,
        Some(instruction.result_register()),
        Some(Source::Register(base)),
        Some(index),
    );
    Some(Decoded { hole, ..row })
}

/// The row of an element store.
pub(super) fn index_write_row(
    region: &LoopRegion,
    facts: Facts,
    instruction: WideInstruction,
) -> Decoded {
    let (value, key) = (
        Some(Source::Register(instruction.register_a())),
        Some(Source::Register(instruction.register_c())),
    );
    let (heap, hole) = element_heap(
        region,
        facts,
        instruction.register_b(),
        (Heap::Store, Heap::TypedStore),
    );
    Decoded {
        base: Some(instruction.register_b()),
        hole,
        ..Decoded::heap(heap, None, value, key)
    }
}
