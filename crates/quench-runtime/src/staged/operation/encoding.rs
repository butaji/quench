//! The record builders of `Operation`: each writes the record a decode arm reads back as its operation,
//! and asserts that it does.

use super::*;

impl<W, P> Operation<W, P> {
    /// The record the `Op::Move` arm of `decode_flow` reads as `Move { destination: a, source: b }`:
    /// that arm's inverse, which a tier's rewrite writes a copy with.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_move(a: Register, b: Register) -> WideInstruction {
        let record = WideInstruction::new(Op::Move, a, b, 0, 0);
        debug_assert!(matches!(Operation::<u64, ()>::of(record),
            Some(Operation::Move { destination, source }) if destination == record.result_register() && source == b));
        record
    }

    /// The record the `Op::Jump` arm of `decode_flow` reads as `Jump`, to the PC `target` (the field
    /// the decode leaves to the dispatcher).
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_jump(target: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Jump, 0, 0, 0, target);
        debug_assert!(
            matches!(Operation::<u64, ()>::of(record), Some(Operation::Jump))
                && record.imm() == target
        );
        record
    }

    // HAND-WRITTEN [list Nop]
    // Why: builds the Nop record by hand and asserts that it decodes back to the Nop row.
    // Delete by: an emit projection of the staged Nop row replaces this builder and its decode assertion.
    /// The record the `Op::Nop` arm of `decode_flow` reads as `Nop`: a marker a rewrite leaves or a
    /// slot a residual clears.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Nop]
    // Why: repeats the Nop tag for the same record builder, so the record shape is fixed here, not by the row.
    // Delete by: one staged row encoder in staged/decode.rs replaces this record build; this duplicate tag goes with it.
    pub fn encode_nop() -> WideInstruction {
        let record = WideInstruction::new(Op::Nop, 0, 0, 0, 0);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Nop)
        ));
        record
    }

    /// The plain call record `decode_call` reads as a call site: callee in `b`, result in `a`,
    /// receiver and arguments from `c` as `imm` lays them out.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Call]
    // Why: builds the plain Call record by hand and asserts that it decodes as a call site.
    // Delete by: an emit projection of the staged Call row replaces this hand-built record and its assertion.
    pub fn encode_call(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Call, a, b, c, imm);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Call(_))
        ));
        record
    }

    /// The construction record `decode_call` reads, over the operands of an original construction.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Construct; dispatches per opcode or row]
    // Why: builds the Construct record by hand and asserts that it decodes as a call or super call.
    // Delete by: an emit projection of the staged Construct row, through staged/call.rs, replaces this builder.
    pub fn encode_construct(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Construct, a, b, c, imm);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Call(_) | Operation::SuperCall { .. })
        ));
        record
    }

    /// The record `decode_get_field` reads as `GetField`: a named read into `a` through the base in
    /// `b`, the lookup in `c` and the atom in `imm`. A record whose `a` carries result flags is one
    /// the decode leaves to the frame, as it leaves any such read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list GetField]
    // Why: builds the GetField record by hand and checks its result register against the decoded lookup.
    // Delete by: an emit projection of the staged GetField row replaces this builder and its destination check.
    pub fn encode_get_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::GetField, a, b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || record.field_lookup().is_none()
                || matches!(Operation::<u64, ()>::of(record),
            Some(Operation::GetField { destination, .. }) if destination == record.result_register())
        );
        record
    }

    /// The record the field-store arm of `decode_property` reads as `SetField` of `a` into the
    /// object in `b`, through the lookup in `c` and atom `imm`.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list SetField]
    // Why: builds the SetField record by hand and checks the store with its own helper.
    // Delete by: an emit projection of the staged SetField row replaces this builder; the store check moves into the row.
    pub fn encode_set_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetField, a, b, c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// The record the field-store arm of `decode_property` reads as the `SetField` of `a` into the
    /// `this` field named by the site in `c` and atom `imm`: the sink of a fused read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_set_this_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetThisField, a, b, c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// Whether `record` decodes as the field store of `value` with the atom and site it holds.
    #[cfg(not(stencil_build))]
    fn stores_field(record: WideInstruction, value: Register) -> bool {
        matches!(Operation::<u64, ()>::of(record), Some(Operation::SetField { value: stored, atom, site, .. })
            if stored == value && atom == record.atom_index() && site == record.cache_site_index())
    }

    /// The record the `Op::LoadCapture` arm of `decode_value` reads as `LoadCapture` into `a` at the
    /// depth and slot `imm` names; a record whose `a` carries result flags the decode leaves to the frame.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_load_capture(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::LoadCapture, a, b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || matches!(Operation::<u64, ()>::of(record),
            Some(Operation::LoadCapture { destination, depth, slot, .. })
                if destination == record.result_register() && depth == record.capture_depth() && slot == record.capture_slot())
        );
        record
    }

}
