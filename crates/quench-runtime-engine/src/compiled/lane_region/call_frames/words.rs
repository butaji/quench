//! The lane's call words (`call_frames`): the words a call reads from the lane's dispatch and cell (the register
//! file's tops, the callee's record and bound closure, the room a call's native frame takes) and the native frame it
//! pushes and pops, each a word of the lane body's own layout.

use super::*;

impl EmitFrame<'_> {
    pub(super) fn call_site(&self) -> Option<CallSite<'_>> {
        match self.site {
            Some(Site::Call(call)) => Some(call),
            _ => None,
        }
    }

    /// The block the call's guards, and a callee that never entered, leave at: the VM's call.
    pub(super) fn helper_block(&self) -> Option<ir::Block> {
        match self.edges {
            Edges::ValueGuarded { miss } => Some(miss),
            _ => None,
        }
    }

    /// The word at `offset` of a proven call's record: the record's address is its symbol's.
    pub(super) fn record_word(
        &self,
        stage: &mut Emit<'_, '_>,
        call: ProvenCall,
        offset: usize,
    ) -> ir::Value {
        let record =
            crate::symbol_words::symbol_address(stage.builder, call.record.0, call.record.1);
        stage.load_u64(CALL_RECORD, record, field(offset))
    }

    /// The word at `offset` of an owned callee's bound closure (`DirectCallee::bound`), which the site's helper call
    /// rebinds: a mutable word, read again after each call out.
    pub(super) fn bound_word(
        &self,
        stage: &mut Emit<'_, '_>,
        owned: &DirectCallee,
        offset: usize,
    ) -> ir::Value {
        let at = stage.constant(std::ptr::from_ref(&owned.bound).addr() as u64);
        stage.load_u64(ENTRY_CELL, at, field(offset))
    }

    /// A word of the dispatch: the addresses of the lane stack's tops and its ends.
    pub(super) fn stack_word(&self, stage: &mut Emit<'_, '_>, offset: usize) -> ir::Value {
        stage.load_u64(DISPATCH, self.payload, field(offset))
    }

    /// The lane stack's values' top, read through the word that holds it: the callee's window begins there.
    pub(super) fn values_top(&self, stage: &mut Emit<'_, '_>) -> ir::Value {
        let values = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.lane_values_top),
        );
        stage.load_u64(DISPATCH, values, 0)
    }

    /// Writes the values' top through its word.
    pub(super) fn set_values_top(&self, stage: &mut Emit<'_, '_>, top: ir::Value) {
        let values = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.lane_values_top),
        );
        stage.store_u64(DISPATCH, values, 0, top);
    }

    /// Whether the arguments of `site` have the entry types of `callee`'s body (`LaneMethod::entry_param_types`): the
    /// argument window's register `k` holds a value of parameter `k`'s type (`self.state`), so the body's proven entry,
    /// which skips those guards, takes them as the caller proved them. A call that does not pass a register window, that
    /// forwards its arguments, or whose target a forwarder names proves none.
    /// An image's proven callee pins no body, so it proves none and enters its cell's entry.
    pub(super) fn arguments_proven(&self, site: &Invocation, callee: DirectSite<'_>) -> bool {
        let DirectSite::Owned(callee) = callee else {
            return false;
        };
        let Some(types) = callee
            .body
            .as_deref()
            .and_then(|body| body.entry_param_types())
        else {
            return false;
        };
        let Arguments::Window { first, count } = site.arguments else {
            return false;
        };
        if site.forwards || callee.forwarder.is_some() || usize::from(count) < types.len() {
            return false;
        }
        types.iter().enumerate().all(|(index, ty)| {
            self.state
                .values
                .get(usize::from(first) + index)
                .is_some_and(|fact| fact.value.ty.is_subtype(*ty))
        })
    }

    /// The entry a direct call enters: the callee's proven entry where the call's arguments are proved to have its
    /// parameter types (`arguments_proven`) and the cell publishes the very body the call pinned (`DirectCallee::body`,
    /// `EntryCell::proven_body`), else the cell's entry. A cell that holds no proven entry, or another body's, enters `entry`.
    pub(super) fn proven_entry(
        &self,
        stage: &mut Emit<'_, '_>,
        callee: DirectSite<'_>,
        cell: ir::Value,
        entry: quench_runtime::staged::machine::CallTarget<ir::Value>,
    ) -> quench_runtime::staged::machine::CallTarget<ir::Value> {
        let DirectSite::Owned(callee) = callee else {
            return entry;
        };
        let (true, Some(body)) = (self.proven_arguments.get(), callee.body.as_ref()) else {
            return entry;
        };
        let proven = stage.entry_target(
            crate::compiled::slow_paths::EngineEntry::CompiledEntry,
            crate::compiled::regions::flags(ENTRY_CELL),
            cell,
            field(std::mem::offset_of!(EntryCell, proven_entry)),
        );
        let owner = stage.load_u64(
            ENTRY_CELL,
            cell,
            field(std::mem::offset_of!(EntryCell, proven_body)),
        );
        let pinned = stage.constant(std::rc::Rc::as_ptr(body).addr() as u64);
        let same_body = stage.sub(owner, pinned);
        let same_body = stage.eq_imm(same_body, 0_u64);
        let present = stage.ne_imm(proven.word(), 0_u64);
        let holds = stage.all(same_body, present);
        stage.select_target(holds, proven, entry)
    }

    /// The total frame count a native header is indexed by (one-frame-one-call.md F5): the frames
    /// below the plain headers (`*activation_count`) plus the plain depth, the count before the push.
    pub(super) fn frame_index(&self, stage: &mut Emit<'_, '_>) -> ir::Value {
        let count_at = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.activation_count),
        );
        let count = stage.load_u64(DISPATCH, count_at, 0);
        let plain = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.plain_depth),
        );
        let depth = stage.load_u64(
            Region::Payload.mutable(),
            plain,
            quench_runtime::staged::frame::PLAIN_DEPTH_AT as i32,
        );
        stage.add(count, depth)
    }

    /// Admit the callee's window to the lane stack's values, and its native header to the plain frames
    /// (the index bound: `index + RECOVERY_ACTIVATIONS_AT + 1 <= plain_depth_limit`), each a room row
    /// leaving at `miss`.
    pub(super) fn admit_stacks(
        &self,
        stage: &mut Emit<'_, '_>,
        callee: DirectSite<'_>,
        cell: ir::Value,
        miss: ir::Block,
    ) -> Option<Room<ir::Value>> {
        let word = std::mem::size_of::<Value>() as u64;
        let top = self.values_top(stage);
        let end = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.lane_values_end),
        );
        // The next window's context words follow the callee's registers (`lane_values::CONTEXT`).
        let next = stage.add_imm(
            top,
            (u64::from(callee.registers())
                + quench_runtime::vm::register_file::FRAME_CONTEXT as u64)
                * word,
        );
        let recovery = stage.load_u64(
            ENTRY_CELL,
            cell,
            field(std::mem::offset_of!(EntryCell, recovery)),
        );
        let recovered_values = stage.load_u64(
            ENTRY_CELL,
            recovery,
            field(std::mem::offset_of!(LaneRecoverySpace, values)),
        );
        let bytes = stage.mul_imm(recovered_values, word);
        let reserved = stage.add(next, bytes);
        admit_room(stage, end, reserved, miss)?;
        let index = self.frame_index(stage);
        let activations = stage.load_u64(
            ENTRY_CELL,
            recovery,
            field(std::mem::offset_of!(LaneRecoverySpace, activations)),
        );
        let frames = stage.add_imm(activations, 1_u64);
        let reserved = stage.add(index, frames);
        let limit_at = self.stack_word(
            stage,
            std::mem::offset_of!(JsStepDispatch, head.plain_depth_limit),
        );
        let limit = stage.load_u64(DISPATCH, limit_at, 0);
        admit_room(stage, limit, reserved, miss)?;
        Some(Room {
            cell,
            top,
            next,
            shadow: index,
        })
    }

    /// The callee's native header (one-frame-one-call.md F5), written below its window with NATIVE_FLAG:
    /// its receiver, the caller's registers, the callee's constant words and the packed word. Its body and
    /// descriptor go in the tables at its index, the plain depth is bumped and the window set as the innermost.
    /// The link (`native_frames::link_header`) fills the call record, caller base, argc and side record.
    /// The words of the callee a native frame's header names: an owned callee's are constants (its descriptor, call
    /// record, caller base and callee word, the last read from its bound closure where the call rebinds), a proven
    /// callee's are words of its record.
    pub(super) fn native_callee_words(
        &self,
        stage: &mut Emit<'_, '_>,
        callee: DirectSite<'_>,
    ) -> (ir::Value, ir::Value, ir::Value, ir::Value) {
        match callee {
            DirectSite::Owned(owned) => (
                address(
                    self.helpers,
                    stage.builder,
                    RelocKind::Descriptor,
                    owned.target.function,
                    std::ptr::from_ref(owned).addr() as u64,
                ),
                stage.constant(owned.call as u64),
                stage.constant(owned.caller_base as u64),
                if self.rebinds.get() {
                    self.bound_word(stage, owned, std::mem::offset_of!(BoundClosure, callee))
                } else {
                    stage.constant(owned.callee.to_bits())
                },
            ),
            DirectSite::Proven(proven) => (
                self.record_word(stage, proven, std::mem::offset_of!(CallRecord, descriptor)),
                self.record_word(stage, proven, std::mem::offset_of!(CallRecord, call)),
                self.record_word(stage, proven, std::mem::offset_of!(CallRecord, caller_base)),
                self.record_word(stage, proven, std::mem::offset_of!(CallRecord, callee)),
            ),
        }
    }

    pub(super) fn push_native(
        &self,
        stage: &mut Emit<'_, '_>,
        callee: DirectSite<'_>,
        this: ir::Value,
        caller_registers: ir::Value,
        room: Room<ir::Value>,
    ) {
        use quench_runtime::staged::{frame::CONTEXT_THIS, protocol};
        let window = room.top;
        let at = Region::Frame.mutable();
        // The words the callee's identity fixes are constants (its function's packed word); the words the binding
        // makes are the record's (a proven callee's), a constant of the owned callee's own.
        let (descriptor, call, caller_base, callee_word) = self.native_callee_words(stage, callee);
        let body = stage.load_u64(
            ENTRY_CELL,
            room.cell,
            field(std::mem::offset_of!(EntryCell, body)),
        );
        let packed = stage.constant(
            u64::from(callee.function())
                | quench_runtime::staged::frame::PLAIN_FLAG
                | quench_runtime::staged::frame::NATIVE_FLAG,
        );
        // Unlike the b-jit call row, which writes the receiver only where the body's `uses_this` cell word says it
        // reads `this`, this writes it always: loading that word here would add a load and a branch to the
        // emitted header, and an unread receiver word is harmless.
        stage.store_u64(at, window, context_at(CONTEXT_THIS), this);
        // The header, the index's entries and the plain frames: the native frame every tier pushes. Its
        // places load after the header's stores, so their addresses are not live across them.
        let header = protocol::BodyHeader {
            call,
            caller_registers,
            caller_base,
            packed,
            callee: callee_word,
        };
        let tops = protocol::PayloadTops {
            payload: self.payload,
        };
        protocol::push_native_frame(
            stage,
            &tops,
            protocol::NativeFrame {
                window,
                header,
                body,
                descriptor,
                index: room.shadow,
                next: room.next,
            },
            |stage| {
                let bodies =
                    self.stack_word(stage, std::mem::offset_of!(JsStepDispatch, head.body_table));
                let descriptors = self.stack_word(
                    stage,
                    std::mem::offset_of!(JsStepDispatch, head.native_table),
                );
                let plain_at = protocol::LaneWords::plain_at(&tops, stage);
                let depth = stage.load_u64(
                    Region::Payload.mutable(),
                    plain_at,
                    quench_runtime::staged::frame::PLAIN_DEPTH_AT as i32,
                );
                protocol::NativePlaces {
                    bodies,
                    descriptors,
                    plain_at,
                    depth,
                }
            },
        );
    }

    /// Pops the callee's native header, where the call began (`Room`): the plain depth drops, the innermost
    /// window becomes the header's caller registers, the body top returns to the index, and the values' top
    /// returns to the window.
    pub(super) fn pop_native(&self, stage: &mut Emit<'_, '_>, room: Room<ir::Value>) {
        use quench_runtime::staged::protocol;
        let tops = protocol::PayloadTops {
            payload: self.payload,
        };
        protocol::pop_native_frame(stage, &tops, room.top, room.shadow, None, |stage| {
            let helper = self
                .helpers
                .target(&mut stage.builder, LaneHelper::PopObservedHeader);
            emit_lane_helper_call(stage.builder, self.payload, helper, &[]);
        });
    }
}
