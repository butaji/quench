//! A row's cold capabilities: what its call-outs call back into (the lane context's hosts, steps and
//! decisions). Each row family names a static table of their derivations (`row_frame_of`), and a step
//! derives a capability from the lane context only where it reads it, so a row's decided path stores none.

use super::*;

/// The derivation of one capability from the lane context, the row's register file and its record.
pub(super) type Derive<T> = fn(*mut LaneContext, Registers, Ip) -> T;

/// The table of a family's derivations (`CapabilityTable`), the frame's view of it (`Capabilities`),
/// and one accessor per capability; a capability with `unless` is its default where the frame's flag
/// of that name holds.
macro_rules! capabilities {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $none:expr $(, unless $flag:ident)?;)*) => {
        /// A row family's derivation of each capability, `NONE`'s where the family makes no such call.
        pub(super) struct CapabilityTable {
            $($(#[$doc])* pub(super) $name: Derive<$ty>,)*
        }

        impl CapabilityTable {
            /// The table of a family that calls back into nothing.
            pub(super) const NONE: Self = Self { $($name: |_, _, _| $none,)* };
        }

        impl Capabilities {
            $(
                $(#[$doc])*
                #[inline(always)]
                pub(super) fn $name(self) -> $ty {
                    $(if self.$flag { return $none; })?
                    (self.table.$name)(self.cx, self.registers, self.ip)
                }
            )*
        }
    };
}

capabilities! {
    /// The lane context and what it makes, for a staged allocation or deletion row.
    host: Option<LaneHost> = None;
    /// The capture stores of the running lane, for a staged capture store.
    captures: Option<CaptureStores> = None;
    /// The running lane's steady decisions, for a staged comparison jump.
    decisions: Option<Decisions> = None;
    /// The slots the running function's captures read from (`capture_reads`), for a staged capture read.
    capture_slots: Option<*const usize> = None;
    /// The running frame's `this` where the lane's context word does not hold it (`this_in_lane`),
    /// read only by a row that asks for `this`.
    frame_this: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> = None;
    /// The running function's `arguments` count in a local slot (`arguments_count`), read only
    /// by the row that asks for it.
    arguments: Option<(*mut (), unsafe fn(*mut (), u16) -> Option<Value>)> = None;
    /// The running activation's kept `arguments` binding, read only by a local read of that slot
    /// (`FLAG_KEPT_MARKER`, `FLAG_KEPT_OBJECT`): the lane context and `kept_arguments_binding`, which
    /// answers the binding's marker or its object (`EnvironmentFrame::arguments_binding`).
    kept_binding: Option<(*mut (), unsafe fn(*mut (), Registers, u16) -> Option<Value>)> = None;
    /// The register a keeping activation's kept values follow its registers from (`ArgumentGet`'s
    /// record `c`, the running function's register count), read by `EnvironmentFrame::argument`.
    kept: u16 = 0;
    /// The window scope of a row whose names resolve through its scope (`ScopeReads`), where the row is one.
    scope: Option<ScopeReads> = None;
    /// The running frame's captured environment, for a staged environment row (`Decoder::Names`).
    environment: Option<EnvironmentReads> = None;
    /// The global object's own data field a global-name store writes through the record's hint,
    /// where the row is a `StoreName` (`global_name_store`).
    global_store: Option<GlobalStore> = None;
    /// The lane's pure binary operation (`binary_values`), which answers a `Binary` or an
    /// `Equality` call-out a row makes where its words do not decide it (`vm_step`).
    binary: Option<(*mut (), unsafe fn(*mut (), u32, Value, Value) -> Option<Value>)> = None, unless binary_declined;
    /// The lane's pure unary operation (`unary_values`), which answers a `Unary` call-out a generic
    /// row makes where its words do not decide it (a template part's ToString of a Number).
    unary: Option<unsafe fn(*mut (), u32, Value) -> Option<Value>> = None;
    /// The lane context and the fast answers of an iteration or for-in call-out (`fast_names_step`), for
    /// the row that makes one (`Decoder::Names`).
    names: Option<(*mut (), NamesStep)> = None;
    /// The lane context a Wasm GC value row's call-out runs in (`wasm_gc_in_lane`), and the record an
    /// indirect target's reference call is at (two records on: the receiver's constant, then the call),
    /// where the row is one.
    gc_values: Option<(*mut (), Ip, GcValueStep)> = None;
    /// The environment clone a `CloneEnv` row makes (`clone_environment_of`).
    clones: Option<EnvironmentClones> = None;
    /// The iterator cleanup stack an `IteratorCleanupPush`/`Pop` row keeps (`iterator_push_in_lane`).
    cleanups: Option<IteratorCleanups> = None;
    /// The string-case index a `StringCaseIndex` row answers (`case_index_in_lane`).
    string_cases: Option<StringCases> = None;
    /// The running function, which a `LoadCallee` row reads (`running_callee`), where the row is one.
    callee: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> = None;
    /// The lane context and the VM's Wasm global load and store, for a staged instance-state row
    /// (`Decoder::WasmState`).
    globals: Option<WasmGlobals> = None;
    /// The lane context's resolver of a Wasm memory value, for a generic memory row that names its
    /// memory by register (`WasmFrame::wasm_memory`), where the row is one (`Decoder::WasmMemory`).
    memories: Option<WasmMemories> = None;
    /// The lane context's vector heap callbacks, for a SIMD row (`Decoder::WasmVector`).
    vectors: Option<WasmVectors> = None;
    /// The VM's element steps an element row's host path runs at its site, where the row is one
    /// that accesses an element (`ElementFrame::index_set_host`, `PropertyFrame::index_get_host`).
    elements: Option<ElementSteps> = None;
    /// The lane context and the completion a raw `WasmReturn64` row hands its returned word
    /// (`lane_complete_wasm_activation`), where the row is one (`returns_raw_row`). `None` otherwise.
    wasm_return: Option<(*mut (), unsafe fn(*mut (), Value) -> Option<Resumed>)> = None;
    /// The activation entries of the running lane context, for a staged prologue row (`PrologueFrame`);
    /// none elsewhere.
    entry: Option<EntryHost> = None;
}

/// A frame's capabilities: its family's table over the lane context, register file and record the row runs.
#[derive(Clone, Copy)]
pub(super) struct Capabilities {
    table: &'static CapabilityTable,
    cx: *mut LaneContext,
    registers: Registers,
    ip: Ip,
    binary_declined: bool,
}

/// Where a frame derives its capabilities from: the lane context and record its row runs, and its family's
/// table.
#[derive(Clone, Copy)]
pub(super) struct CapabilitySource {
    cx: *mut LaneContext,
    ip: Ip,
    table: &'static CapabilityTable,
}

impl CapabilitySource {
    /// The source of a frame that calls back into nothing.
    pub(super) const NONE: Self = Self::of(
        std::ptr::null_mut(),
        std::ptr::null(),
        &CapabilityTable::NONE,
    );

    #[inline(always)]
    pub(super) const fn of(cx: *mut LaneContext, ip: Ip, table: &'static CapabilityTable) -> Self {
        Self { cx, ip, table }
    }
}

/// The lane's hosts in the lane context `cx`, for a family whose allocation and deletion call-outs make
/// their values there.
#[inline(always)]
pub(super) fn hosted(cx: *mut LaneContext, _: Registers, _: Ip) -> Option<LaneHost> {
    Some(LaneHost::of(cx))
}

impl<const ACC: u8> LaneFrame<ACC> {
    /// The capabilities the row's family gives it over its register file.
    #[inline(always)]
    pub(super) fn capabilities(&self) -> Capabilities {
        let CapabilitySource { cx, ip, table } = self.source;
        Capabilities {
            table,
            cx,
            registers: self.registers,
            ip,
            binary_declined: self.binary_declined,
        }
    }
}
