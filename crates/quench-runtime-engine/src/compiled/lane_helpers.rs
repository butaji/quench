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
    Call => crate::dispatch_fast::body_call_helper,
    /// A loop region's call (`dispatch_fast::region_call_in_lane`).
    RegionCall => crate::dispatch_fast::region_call_in_lane,
    /// A construction of the body's own, by the call protocol (`dispatch_fast::body_construct_helper`).
    ConstructCall => crate::dispatch_fast::body_construct_helper,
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
}

thread_local! {
    /// While a body names its helpers by symbol (`LaneHelpers::names_symbols`): whether it folded a slow
    /// path no helper names, an address of this process its code must not hold.
    static NAMING_SYMBOLS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaneHelpers {
    Process(&'static [*const (); LaneHelper::COUNT]),
    /// The compile target "ahead": every run-time address `RelocKind` names is a symbol (`Process`, "live", embeds them).
    Ahead,
}
/// The process helper table a JIT publication binds.
pub(crate) fn process_lane_helpers() -> LaneHelpers {
    LaneHelpers::Process(LaneHelper::addresses())
}

impl LaneHelpers {}

/// Immutable host-specific helper addresses, resolved by the running image.
/// The table and every code pointer have process lifetime; obtaining it has no effects.
#[cfg(feature = "native-execution")]
pub fn native_js_lane_helpers() -> *const () {
    LaneHelper::addresses().as_ptr().cast()
}
