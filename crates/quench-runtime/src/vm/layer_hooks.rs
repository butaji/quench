//! Calls from the VM core into its layer crates. A layer crate (`quench-runtime-intl`: Intl
//! and Temporal) sits above the core and adds behaviour the core reaches from a few places (the
//! native dispatch, construction, a handful of builtins). Each such entry is declared once here:
//! the core calls it through a link-time symbol that the layer defines with `#[unsafe(no_mangle)]`
//! and checks against `signatures` (`const _: signatures::name = definition;`), so a signature
//! change fails the layer's build instead of linking a mismatched call. The binary that links
//! the core links its layers too (the `quench-runtime` facade).
use super::*;

mod linked;
pub use linked::Linked;

/// The calls from the core into its engine layer (`quench-runtime-engine`), an `extern "Rust"`
/// block of symbols the engine defines (`#[unsafe(no_mangle)]`). The core's own library tests
/// link no engine: there each symbol is defined to panic by name, so a test that runs a
/// program through the engine fails at once (it belongs in the engine's `core_tests`).
macro_rules! engine_hooks {
    ($($(#[$meta:meta])* $safety:ident fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?;)*) => {
        unsafe extern "Rust" {
            $($(#[$meta])* $safety fn $name($($arg: $ty),*) $(-> $ret)?;)*
        }
        /// The engine's symbols in the core's library tests, which link no engine.
        #[cfg(test)]
        mod engine_absent {
            use super::*;
            $(
                $(#[$meta])*
                #[unsafe(no_mangle)]
                unsafe fn $name($(_: $ty),*) $(-> $ret)? {
                    crate::vm::layer_hooks::engine_absent(stringify!($name))
                }
            )*
        }
    };
}
pub(crate) use engine_hooks;

/// What an engine entry does in the core's library tests (`engine_hooks!`).
#[cfg(test)]
pub(crate) fn engine_absent(name: &str) -> ! {
    panic!(
        "`{name}`: the core's library tests link no engine; a test that runs a program belongs in quench-runtime-engine's core_tests"
    )
}

/// What a layer entry answers in the core's library tests (`layer_hooks!`).
#[cfg(test)]
pub(crate) trait Absent {
    fn absent(name: &str) -> Self;
}

#[cfg(test)]
impl Absent for () {
    fn absent(_: &str) {}
}

#[cfg(test)]
impl Absent for u64 {
    fn absent(name: &str) -> Self {
        engine_absent(name)
    }
}

#[cfg(test)]
impl<T> Absent for Result<T, String> {
    fn absent(name: &str) -> Self {
        engine_absent(name)
    }
}

macro_rules! layer_hooks {
    ($($(#[$meta:meta])* $safety:ident fn $name:ident => $symbol:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty;)*) => {
        unsafe extern "Rust" {
            $($safety fn $symbol($($arg: $ty),*) -> $ret;)*
        }
        $(layer_hooks!(@entry $safety [$(#[$meta])*] $name $symbol ($($arg: $ty),*) $ret);)*
        /// The layer's symbols in the core's library tests, which link no engine: an entry with
        /// no result has nothing to do there (no engine made code, views or a lane run), and
        /// one with a result fails by name (`engine_absent`).
        #[cfg(test)]
        mod layer_absent {
            #[allow(unused_imports)]
            use super::*;
            $(
                #[unsafe(no_mangle)]
                fn $symbol($(_: $ty),*) -> $ret {
                    <$ret as crate::vm::layer_hooks::Absent>::absent(stringify!($symbol))
                }
            )*
        }
        /// The type of each layer entry, which its definition is checked against.
        pub mod signatures {
            use super::*;
            $(#[allow(non_camel_case_types)] pub type $name = layer_hooks!(@type $safety ($($ty),*) $ret);)*
        }
    };
    (@entry safe [$($meta:tt)*] $name:ident $symbol:ident ($($arg:ident: $ty:ty),*) $ret:ty) => {
        $($meta)*
        #[inline]
        pub fn $name($($arg: $ty),*) -> $ret {
            $symbol($($arg),*)
        }
    };
    (@entry unsafe [$($meta:tt)*] $name:ident $symbol:ident ($($arg:ident: $ty:ty),*) $ret:ty) => {
        $($meta)*
        #[inline]
        pub unsafe fn $name($($arg: $ty),*) -> $ret {
            // SAFETY: the caller's contract is the entry's.
            unsafe { $symbol($($arg),*) }
        }
    };
    (@type safe ($($ty:ty),*) $ret:ty) => { fn($($ty),*) -> $ret };
    (@type unsafe ($($ty:ty),*) $ret:ty) => { unsafe fn($($ty),*) -> $ret };
}

/// Every Intl and Temporal entry, once. Each site expands it with its own callback: the core's
/// forwarders and link-time symbols (`intl_forwarders`), the layer's definitions
/// (`quench-runtime-intl`), and the no-Intl stubs (`quench-layers`). An entry takes the VM and the
/// program first, and answers a `JsError` result. The layer's definition calls the `Vm` method of
/// the same name.
#[macro_export]
#[doc(hidden)]
macro_rules! for_each_intl_hook {
    ($callback:ident) => {
        $callback! {
            /// The Intl and Temporal natives of `TABLE_ROUTES`.
            fn intl_temporal_call(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, native: $crate::library_surface::Native, this: $crate::Value, args: &[$crate::Value]) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_intl_temporal_call;
            /// The Intl and Temporal constructors of `construct_native_with_new_target`.
            fn intl_temporal_construct(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, native: $crate::library_surface::Native, args: &[$crate::Value], new_target: $crate::Value) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_intl_temporal_construct;
            /// `Number.prototype.toLocaleString` and `BigInt.prototype.toLocaleString` with Intl.
            fn intl_format_primitive(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, value: $crate::Value, args: &[$crate::Value]) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_intl_format_primitive;
            /// Installs `Intl` on a realm's global object.
            fn install_intl_for_realm(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, global: $crate::Value, object_prototype: $crate::Value) -> Result<(), $crate::vm::error::JsError> => quench_layer_install_intl_for_realm;
            /// `Date.prototype.toLocale*String`.
            fn intl_date_to_locale_string(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, native: $crate::library_surface::Native, this: $crate::Value, args: &[$crate::Value]) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_intl_date_to_locale_string;
            /// The realm's `Temporal.Instant` constructor.
            fn temporal_instant_constructor(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_temporal_instant_constructor;
            /// A `Temporal.Instant` at `epoch` nanoseconds.
            fn make_temporal_instant(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, epoch: i128, new_target: $crate::Value) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_make_temporal_instant;
            /// CanonicalizeLocaleList.
            fn canonical_locale_list(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, locales: Option<$crate::Value>) -> Result<Vec<String>, $crate::vm::error::JsError> => quench_layer_canonical_locale_list;
            /// The collation `String.prototype.localeCompare` compares with.
            fn locale_compare_collation(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, locales: $crate::Value, options: $crate::Value) -> Result<std::rc::Rc<$crate::vm::intl_core::Collation>, $crate::vm::error::JsError> => quench_layer_locale_compare_collation;
            /// `%SegmentIteratorPrototype%.next`.
            fn intl_segment_iterator_next(vm: &mut $crate::vm::Vm, p: &$crate::bytecode::ResidualProgram, iterator: $crate::Value) -> Result<$crate::Value, $crate::vm::error::JsError> => quench_layer_intl_segment_iterator_next;
        }
    };
}

/// The link-time symbols of the Intl and Temporal entries, and the core's forwarders to them.
/// The layer defines each symbol; a binary without the layer links the no-Intl stubs.
macro_rules! intl_forwarders {
    ($($(#[$meta:meta])* fn $name:ident($vm:ident: $vm_ty:ty, $p:ident: $p_ty:ty $(, $arg:ident: $ty:ty)*) -> Result<$ok:ty, $err:ty> => $symbol:ident;)*) => {
        unsafe extern "Rust" {
            $(safe fn $symbol($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, $err>;)*
        }
        $(
            $(#[$meta])*
            #[inline]
            pub fn $name($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, $err> {
                $symbol($vm, $p $(, $arg)*)
            }
        )*
    };
}

crate::for_each_intl_hook!(intl_forwarders);

layer_hooks! {
    /// Installs the JIT's compile routes (the engine's `jit_routes`) and every lane handler, as
    /// `Vm::new` makes a runtime: a VM only restored at rest (`Vm::new_at_rest`) names neither.
    safe fn enable_jit => quench_layer_enable_jit() -> ();
    /// Forgets the lane's inlined views (N7) among `views`, as the program arena holding them drops:
    /// a later program's views may take their addresses.
    safe fn forget_lane_views => quench_engine_forget_lane_views(views: &[engine_types::LaneView]) -> ();
    /// Refreshes the current lane's pointers after field storage moves, if a lane is bound.
    safe fn rebind_lane_field_entries => quench_engine_vm_rebind_lane_field_entries(vm: &Vm) -> ();
    /// Ends the lane run this thread's lane frame is bound to, as a VM's programs drop: a later VM
    /// may take their addresses and the VM's own.
    safe fn end_lane_run => quench_engine_end_lane_run() -> ();
    /// The engine build an ahead image is lowered for (`AHEAD_BUILD_ID_MARK`).
    safe fn engine_build_id => quench_engine_build_id() -> u64;
    /// Adopts a statically linked image table (`NativeJsProgram::from_linked_image`).
    ///
    /// # Safety
    /// `image` must be the aligned entry-table symbol for this exact program, emitted by this
    /// build's object linker; its code, image file and records must live for the process's lifetime.
    unsafe fn native_from_linked_image => quench_engine_native_from_linked_image(program: ResidualProgram, image: *const u8) -> Result<engine_types::NativeJsProgram, String>;
}
