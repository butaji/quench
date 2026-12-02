//! The lane helpers a compiled body calls: the inventory of helper functions and their symbols, the slow paths a lowering names by symbol, and the helper table a publication binds.

use super::*;

/// The host-specific semantic helpers a lane body calls where its native path does not
/// apply: the VM's own field-cache read and its logged own-field store, each the rule the
/// lane's handlers run (`Vm::cached_field_hit`, `Vm::primary_own_field_store_hit`).
macro_rules! lane_helper_inventory {
    ($($(#[$attr:meta])* $name:ident => $address:expr),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum LaneHelper { $($(#[$attr])* $name),+ }
        impl LaneHelper {
            pub(crate) const COUNT: usize = [$(stringify!($name)),+].len();
            /// Each helper's name, by its index (`addresses`).
            const NAMES: [&'static str; Self::COUNT] = [$(stringify!($name)),+];
            /// The name of helper number `index` (`Symbol::Helper`), as an image's demand lists it.
            pub(crate) fn name(index: usize) -> Option<&'static str> { Self::NAMES.get(index).copied() }
            pub(crate) fn addresses() -> &'static [*const (); Self::COUNT] {
                &[$($address as *const ()),+]
            }
        }
        // A lane helper is a declared call target: by this process's address (a slow path), read
        // from a bound table, or by its linked symbol (`LaneHelpers::target`).
        impl quench_runtime::staged::machine::slow_path_seal::Declared for LaneHelper {}
        impl quench_runtime::staged::machine::EntrySource for LaneHelper {}
        impl quench_runtime::staged::machine::SlowPath for LaneHelper {
            #[inline]
            fn address(self) -> usize { Self::addresses()[self as usize] as usize }
        }

        /// Defines the symbol `quench_lane_helper_<Name>` of every lane helper: a tail
        /// jump to the helper, so a call through it is the helper's own (every register and the
        /// stack as the caller left them). These are the symbols an ahead image's object imports
        /// (`aot_image::object`, `lane_helper_symbol`). An executable's export macro instantiates
        /// this once (`export_native_js_operations!`); each trampoline lies in a section of its own,
        /// so the function itself runs nothing and the linker keeps only the ones an image names.
        #[doc(hidden)]
        #[inline(never)]
        // The labels are the exported symbols themselves, defined once: the one instantiation is
        // the executable's, never inlined.
        #[allow(named_asm_labels)]
        pub fn define_lane_helper_symbols() {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            // SAFETY: the template only lays out code in another section; it runs no instruction here.
            unsafe {
                core::arch::asm!(
                    $(concat!(".pushsection .text.quench_lane_helper_", stringify!($name), ",\"ax\",@progbits\n.globl quench_lane_helper_", stringify!($name), "\n.p2align 4\nquench_lane_helper_", stringify!($name), ":\njmp {", stringify!($name), "}\n.popsection"),)+
                    $($name = sym $address),+,
                    options(nomem, nostack, preserves_flags),
                );
            }
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            // SAFETY: as above.
            unsafe {
                core::arch::asm!(
                    $(concat!(".pushsection .text.quench_lane_helper_", stringify!($name), ",\"ax\",@progbits\n.globl quench_lane_helper_", stringify!($name), "\n.p2align 4\nquench_lane_helper_", stringify!($name), ":\nb {", stringify!($name), "}\n.popsection"),)+
                    $($name = sym $address),+,
                    options(nomem, nostack, preserves_flags),
                );
            }
            // Mach-O has no `.pushsection`; the trampolines are laid out in this function's own
            // section, which never runs (the instance exists for its symbols alone).
            #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
            // SAFETY: as above. `.subsections_via_symbols` makes each trampoline its own
            // subsection, so `ld64 -dead_strip` keeps only the helpers an image names.
            unsafe {
                core::arch::asm!(
                    $(concat!(".globl _quench_lane_helper_", stringify!($name), "\n.p2align 2\n_quench_lane_helper_", stringify!($name), ":\nb {", stringify!($name), "}"),)+
                    ".subsections_via_symbols",
                    $($name = sym $address),+,
                    options(nomem, nostack, preserves_flags),
                );
            }
            #[cfg(all(target_vendor = "apple", target_arch = "x86_64"))]
            // SAFETY: as above. `.subsections_via_symbols` makes each trampoline its own
            // subsection, so `ld64 -dead_strip` keeps only the helpers an image names.
            unsafe {
                core::arch::asm!(
                    $(concat!(".globl _quench_lane_helper_", stringify!($name), "\n.p2align 4\n_quench_lane_helper_", stringify!($name), ":\njmp {", stringify!($name), "}"),)+
                    ".subsections_via_symbols",
                    $($name = sym $address),+,
                    options(nomem, nostack, preserves_flags),
                );
            }
        }
    };
}

/// The symbol an ahead image's object names lane helper `index` by (`define_lane_helper_symbols`).
// HAND-WRITTEN [lane handler]
// Why: names each lane helper symbol by hand, a table that mirrors the helper inventory below it.
// Delete by: the emit projection for each helper, through compiled/emit_machine, should own the symbol and drop this name table.
pub(crate) fn lane_helper_symbol(index: usize) -> Option<String> {
    LaneHelper::NAMES
        .get(index)
        .map(|name| format!("quench_lane_helper_{name}"))
}
lane_helper_inventory! {
    FunctionCapture => function_capture_read_in_lane,
    /// A leave's boxing of an unboxed double (`box_number_in_lane`): out of line, as leaves are cold.
    BoxNumber => box_number_in_lane,
    FieldGet => field_get_in_lane,
    /// The count of the entry function's `arguments` (`body_arguments_length_in_lane`).
    ArgumentsLength => crate::dispatch_fast::body_arguments_length_in_lane,
    /// One kept `arguments` element (`body_argument_get_in_lane`).
    ArgumentGet => crate::dispatch_fast::body_argument_get_in_lane,
    FieldSet => field_set_in_lane,
    Call => crate::dispatch_fast::body_call_helper,
    /// A loop region's call (`dispatch_fast::region_call_in_lane`).
    RegionCall => crate::dispatch_fast::region_call_in_lane,
    IndexSet => index_set_in_lane,
    /// Room for a loop's append to a dense array (`array_append_room_in_lane`).
    AppendRoom => array_append_room_in_lane,
    /// Whether no prototype of an array holds an index (`prototypes_hold_no_index`), for a loop's
    /// element search (`Lowering::element_search`).
    PrototypesHoldNoIndex => prototypes_hold_no_index_in_lane,
    FunctionBinding => function_binding_in_lane,
    InterruptOwner => interrupt_owner_in_lane,
    GlobalGet => global_get_in_lane,
    FieldWriteAdmission => field_write_admission_in_lane,
    CallBudget => call_budget_in_lane,
    AdmittedFunctionBinding => admitted_function_binding_in_lane,
    /// An outer capture's read (`dispatch_fast::body_capture_in_lane`).
    CaptureGet => crate::dispatch_fast::body_capture_in_lane,
    /// A capture's store (`dispatch_fast::body_capture_store_in_lane`).
    CaptureSet => crate::dispatch_fast::body_capture_store_in_lane,
    /// Strict equality of two distinct strings or BigInts (`strict_equal_cells_in_lane`).
    StrictEqual => strict_equal_cells_in_lane,
    /// `instanceof` by its steady case (`instance_of_in_lane`).
    InstanceOf => instance_of_in_lane,
    /// A fused `typeof` test of a heap value (`typeof_is_in_lane`).
    TypeofIs => typeof_is_in_lane,
    /// The `typeof` name index of any value (`typeof_index_in_lane`).
    TypeofIndex => typeof_index_in_lane,
    /// A planned construction (`construct_in_lane`).
    Construct => constructions::construct_in_lane,
    ConstructReceiver => constructions::construct_receiver_in_lane,
    /// Whether a construct plan holds (`dispatch_fast::construct_plan_holds`).
    ConstructPlanHolds => constructions::construct_plan_holds_in_lane,
    /// A construction of the body's own, by the call protocol (`dispatch_fast::body_construct_helper`).
    ConstructCall => crate::dispatch_fast::body_construct_helper,
    /// A body's uncaught `throw`, stashed for its native callers and the lane (`compiled_raise`).
    Raise => compiled_raise,
    /// The exception a callee left in `Vm::lane_raised`, for a handler of the caller's own (`take_raised_in_lane`).
    TakeRaised => take_raised_in_lane,
    /// An object literal's and an array literal's allocation.
    NewObject => compiled_new_object,
    NewArray => new_array_in_lane,
    /// An array literal of program constants (`new_const_array_in_lane`).
    NewConstArray => new_const_array_in_lane,
    /// A two-property object literal's allocation (`new_object_pair_in_lane`).
    NewObjectPair => new_object_pair_in_lane,
    Binary => binary_in_lane,
    /// A scalar native's call on its in-place case (`lane_allocations::scalar_native_in_lane`).
    ScalarNative => scalar_native_in_lane,
    /// A store that may add its property (`field_add_in_lane`).
    FieldAdd => field_add_in_lane,
    /// The slow arm of a loop's hoisted typed array view proof (`typed_array_view_in_lane`).
    TypedArrayView => typed_array_view_in_lane,
    /// `+` of strings (`dispatch_fast::body_string_concat`), named by the b-jit call planner
    /// (`base_region::call_plan`), which the whole-function planner will consume.
    #[allow(dead_code)]
    StringConcat => crate::dispatch_fast::body_string_concat,
    /// A VM operation a staged row calls out for (`dispatch_fast::vm_operation_step`).
    VmStep => crate::dispatch_fast::vm_operation_step,
    /// A fixed-shape object the record defines, made by the lane's allocator (`dispatch_fast::lane_allocate_step`).
    AllocateStep => crate::dispatch_fast::lane_allocate_step,
    /// An instruction whose general step runs in place (`dispatch_fast::body_general_step`), which the b-jit's
    /// helper steps and stepped calls make (`base_region::steps`).
    Step => crate::dispatch_fast::body_general_step,
    /// `Step` for an instruction the planner decoded (`CallRow::HelperPacked`): a covered family runs it directly
    /// (`dispatch_fast::lane_body_step_packed`).
    StepPacked => crate::dispatch_fast::lane_body_step_packed,
    /// A loop's interpreter kernel on the loop's entry edge, which the b-jit plans before its head (`base_region::kernel_entries`).
    KernelStep => base_body::kernel_step_in_lane,
    /// ToBoolean of a value its cell decides (`truthy_in_lane`).
    Truthy => truthy_in_lane,
    /// The array storage proofs a shorter array falsifies (`retire_array_proofs_in_lane`).
    RetireArrayProofs => retire_array_proofs_in_lane,
    /// A native header Rust observed (spilled or linked) pops where Rust keeps it (`pop_observed_header_in_lane`).
    PopObservedHeader => pop_observed_header_in_lane,
    /// An object literal over a register window (`new_object_literal_in_lane`).
    NewObjectLiteral => new_object_literal_in_lane,
    /// A closure over the frame's environment (`new_closure_in_lane`).
    NewClosure => new_closure_in_lane,
    /// A literal template's value (`new_template_in_lane`).
    NewTemplate => new_template_in_lane,
    /// A string concatenation of pure parts (`new_concat_in_lane`).
    NewConcat => new_concat_in_lane,
    /// `+` of two operands that become strings without guest code (`concat_pair_in_lane`).
    ConcatPair => concat_pair_in_lane,
    /// A rope's flat form as a new string of its own, for a loop's entry (`flatten_string_in_lane`).
    FlattenString => flatten_string_in_lane,
    /// A regexp literal's fresh object of its site's template (`new_regexp_in_lane`).
    NewRegExp => lane_new_regexp,
    /// A decision of two words the call-out carries, which needs no VM record
    /// (`dispatch_fast::decide_comparison`).
    Decide => crate::dispatch_fast::decide_comparison,
    /// A handler's entry in the frame, for the exception it catches (`dispatch_fast::handler_edge`).
    HandlerEdge => crate::dispatch_fast::handler_edge,
    /// The runtime's Number remainder leaf (`RuntimeSlowPath::NumberRemainder`), which a body naming
    /// its helpers by symbol calls by this one (`slow_path_symbol`).
    NumberRemainder => quench_runtime::vm::operations::number_remainder,
    /// A local, capture or name access's step over the running window or frame (`dispatch_fast::owner_step`): the owner
    /// step alone, which a helper row or slow arm of such an instruction makes in place of the general step.
    OwnerStep => crate::dispatch_fast::owner_step,
    /// A constant's load into its register (`base_body::constant_step`): the running program's materialized constant,
    /// which an image body cannot fold (a string's address is the run's), in place of the general step.
    ConstantStep => base_body::constant_step,
    /// An operator or comparison jump over registers and constants (`base_body::value_step`): the VM's operator on their
    /// values, in place of the general step.
    ValueStep => base_body::value_step,
    ClosureStep => base_body::closure_step,
    AllocationStep => base_body::allocation_step,
    ThrowStep => base_body::throw_step,
    DefineElementStep => base_body::define_element_step,
    CallOutStep => base_body::call_out_step,
    /// A collection lookup a call runs by its callee's identity (`lane_allocations::collection_lookup_in_lane`).
    CollectionLookup => collection_lookup_in_lane,
}

thread_local! {
    /// While a body names its helpers by symbol (`LaneHelpers::names_symbols`): whether it folded a slow
    /// path no helper names, an address of this process its code must not hold.
    static NAMING_SYMBOLS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// A lowering whose code names its helpers by symbol: the slow paths it calls become helper symbols
/// (`slow_path_symbol`), and one that has no helper fails it (`folded`).
pub(crate) struct NamingSymbols(Option<bool>);

impl NamingSymbols {
    pub(crate) fn enter(helpers: LaneHelpers) -> Self {
        Self(NAMING_SYMBOLS.with(|naming| naming.replace(helpers.names_symbols().then_some(false))))
    }
    /// Whether the lowering folded a slow path's process address.
    pub(crate) fn folded(&self) -> bool {
        NAMING_SYMBOLS.with(|naming| naming.get() == Some(true))
    }
}

impl Drop for NamingSymbols {
    fn drop(&mut self) {
        NAMING_SYMBOLS.with(|naming| naming.set(self.0));
    }
}

/// The helper symbol a body naming its helpers by symbol calls slow path `address` by, or `None` where it
/// takes the address itself (a live body, or a slow path no helper names, which fails the lowering).
pub(crate) fn slow_path_symbol(func: &mut ir::Function, address: usize) -> Option<ir::GlobalValue> {
    NAMING_SYMBOLS.with(|naming| {
        naming.get()?;
        let helper = LaneHelper::addresses()
            .iter()
            .position(|helper| *helper as usize == address);
        if helper.is_none() {
            naming.set(Some(true));
        }
        Some(quench_runtime::vm::jit_backend::declare_symbol(
            func,
            RelocKind::Helper as u32,
            helper? as u32,
        ))
    })
}
pub(crate) const NATIVE_ATOM_TABLE_OFFSET: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaneHelpers {
    /// A frameless Number region: no VM helper capability, helpers named by symbol.
    Numeric,
    Process(&'static [*const (); LaneHelper::COUNT]),
    /// The compile target "ahead": every run-time address `RelocKind` names is a symbol (`Process`, "live", embeds them).
    Ahead,
    Linked(u32, u32),
    Bound(ir::Value, u32),
}
/// The process helper table a JIT publication binds.
pub(crate) fn process_lane_helpers() -> LaneHelpers {
    LaneHelpers::Process(LaneHelper::addresses())
}

impl LaneHelpers {
    /// Whether this is a frameless Number region, which has no VM helper capability.
    pub(super) fn is_numeric(self) -> bool {
        matches!(self, Self::Numeric)
    }

    /// Whether helper addresses are symbols a loader resolves, not addresses of this process.
    pub(crate) fn links(self) -> bool {
        !matches!(self, Self::Process(_))
    }

    /// The word of program atom `atom`: its id now for a live lowering; for a linking one the
    /// symbol of an ahead image, or the object's atom table entry (`NATIVE_ATOM_TABLE_OFFSET`
    /// symbols after its narrow table) the loader's namespace check proves to hold the id.
    pub(crate) fn atom_word(self, builder: &mut FunctionBuilder<'_>, atom: u32) -> ir::Value {
        match self {
            Self::Process(_) => object_slots::emit(builder).constant(u64::from(atom)),
            Self::Numeric => lane_region::atom_symbol(builder, atom),
            // An ahead image's atom is a word beside its code (`Symbol::Atom`), which the loader
            // fills with the running VM's id: an image's atom numbers are its build's, not this
            // VM's, and an `adrp` can reach a word but not an immediate.
            Self::Ahead => {
                use quench_runtime::staged::machine::{Lane, Unary};
                let base = lane_region::atom_symbol(builder, atom);
                let mut stage = object_slots::emit(builder);
                let word = stage.raw_load(Lane::I32, invariant(), base, 0);
                stage.raw_unary(Unary::ZeroExtend(Lane::I64), word)
            }
            Self::Linked(_, narrow) | Self::Bound(_, narrow) => {
                use quench_runtime::staged::machine::{Lane, Unary};
                let table = linked_data_symbol(builder, narrow + NATIVE_ATOM_TABLE_OFFSET);
                let mut stage = object_slots::emit(builder);
                let base = stage.symbol_address(table);
                let word = stage.raw_load(
                    Lane::I32,
                    invariant(),
                    base,
                    (atom as usize * std::mem::size_of::<u32>()) as i32,
                );
                stage.raw_unary(Unary::ZeroExtend(Lane::I64), word)
            }
        }
    }

    /// `helper` as a call target: its symbol, or the table's entry (a symbol per use in live lane
    /// bodies costs raytrace compile Ir +17.5%, run-only +0.6%).
    pub(super) fn target(
        self,
        builder: &mut FunctionBuilder<'_>,
        helper: LaneHelper,
    ) -> quench_runtime::staged::machine::CallTarget<ir::Value> {
        if self.names_symbols() {
            let symbol = quench_runtime::vm::jit_backend::declare_symbol(
                builder.func,
                RelocKind::Helper as u32,
                helper as u32,
            );
            return object_slots::emit(builder).symbol_target(helper, symbol);
        }
        let mut stage = object_slots::emit(builder);
        match self.table_address(helper) {
            HelperAddress::Embedded => stage.slow_path_target(helper),
            HelperAddress::Loaded { table, offset } => {
                stage.entry_target(helper, invariant(), table, offset)
            }
        }
    }

    /// Whether helpers are symbols a loader resolves, not table entries.
    pub(crate) fn names_symbols(self) -> bool {
        matches!(self, Self::Numeric | Self::Ahead)
    }

    /// Where the address of `helper` in this process's table is: embedded, or loaded from the bound one.
    pub(super) fn table_address(self, helper: LaneHelper) -> HelperAddress {
        match self {
            Self::Numeric => unreachable!("a frameless Number region names its helper by symbol"),
            Self::Ahead => unreachable!("an ahead region names its helper by symbol"),
            Self::Process(_) => HelperAddress::Embedded,
            Self::Bound(table, _) => HelperAddress::Loaded {
                table,
                offset: (helper as usize * std::mem::size_of::<usize>()) as i32,
            },
            Self::Linked(..) => unreachable!("linked helpers bind at region entry"),
        }
    }
}

/// Where a helper's address is: a constant, or an entry of the table a region bound.
#[derive(Clone, Copy)]
pub(super) enum HelperAddress {
    Embedded,
    Loaded { table: ir::Value, offset: i32 },
}

/// Immutable host-specific helper addresses, resolved by the running image.
/// The table and every code pointer have process lifetime; obtaining it has no effects.
#[cfg(feature = "native-execution")]
pub fn native_js_lane_helpers() -> *const () {
    LaneHelper::addresses().as_ptr().cast()
}
