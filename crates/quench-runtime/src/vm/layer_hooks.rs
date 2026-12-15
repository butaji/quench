//! Calls from the VM core into its layer crates. A layer crate (`quench-runtime-intl`: Intl
//! and Temporal) sits above the core and adds behaviour the core reaches from a few places (the
//! native dispatch, construction, a handful of builtins). Each such entry is declared once here:
//! the core calls it through a link-time symbol that the layer defines with `#[unsafe(no_mangle)]`
//! and checks against `signatures` (`const _: signatures::name = definition;`), so a signature
//! change fails the layer's build instead of linking a mismatched call. The binary that links
//! the core links its layers too (the `quench-runtime` facade).
use super::*;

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
        /// The type of each engine entry, which its definition is checked against.
        #[allow(non_camel_case_types)]
        pub mod signatures {
            use super::*;
            $($(#[$meta])* pub type $name = engine_hooks!(@type $safety ($($ty),*) $(-> $ret)?);)*
        }
    };
    (@type safe ($($ty:ty),*) $(-> $ret:ty)?) => { fn($($ty),*) $(-> $ret)? };
    (@type unsafe ($($ty:ty),*) $(-> $ret:ty)?) => { unsafe fn($($ty),*) $(-> $ret)? };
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
        #[allow(non_camel_case_types)]
        pub mod signatures {
            use super::*;
            $(pub type $name = layer_hooks!(@type $safety ($($ty),*) $ret);)*
        }
    };
    (@entry safe [$($meta:tt)*] $name:ident $symbol:ident ($($arg:ident: $ty:ty),*) $ret:ty) => {
        $($meta)*
        #[inline(always)]
        pub fn $name($($arg: $ty),*) -> $ret {
            $symbol($($arg),*)
        }
    };
    (@entry unsafe [$($meta:tt)*] $name:ident $symbol:ident ($($arg:ident: $ty:ty),*) $ret:ty) => {
        $($meta)*
        #[inline(always)]
        pub unsafe fn $name($($arg: $ty),*) -> $ret {
            // SAFETY: the caller's contract is the entry's.
            unsafe { $symbol($($arg),*) }
        }
    };
    (@type safe ($($ty:ty),*) $ret:ty) => { fn($($ty),*) -> $ret };
    (@type unsafe ($($ty:ty),*) $ret:ty) => { unsafe fn($($ty),*) -> $ret };
}

/// The Intl and Temporal entries, called through the layer the binary installs
/// (`install_intl`), so an image whose program cannot reach Intl or Temporal links none of the
/// layer: an entry it never installed throws.
macro_rules! intl_hooks {
    ($($(#[$meta:meta])* fn $name:ident => $symbol:ident($vm:ident: $vm_ty:ty, $p:ident: $p_ty:ty $(, $arg:ident: $ty:ty)* $(,)?) -> Result<$ok:ty, JsError>;)*) => {
        unsafe extern "Rust" {
            $(safe fn $symbol($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, JsError>;)*
        }
        /// The layer's entries, by name.
        struct IntlLayer {
            $($name: fn($vm_ty, $p_ty $(, $ty)*) -> Result<$ok, JsError>,)*
        }
        static INTL: std::sync::OnceLock<IntlLayer> = std::sync::OnceLock::new();
        /// Links the Intl and Temporal layer into this binary and makes its entries callable;
        /// the first installation holds.
        pub fn install_intl() {
            INTL.get_or_init(|| IntlLayer { $($name: $symbol,)* });
        }
        $(
            $(#[$meta])*
            #[inline]
            pub fn $name($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, JsError> {
                match INTL.get() {
                    Some(layer) => (layer.$name)($vm, $p $(, $arg)*),
                    None => Err($vm.type_error($p, "Intl and Temporal are not linked into this image".into())),
                }
            }
        )*
        /// The type of each Intl entry, which its definition is checked against.
        #[allow(non_camel_case_types)]
        pub mod intl_signatures {
            use super::*;
            $(pub type $name = fn($vm_ty, $p_ty $(, $ty)*) -> Result<$ok, JsError>;)*
        }
    };
}

layer_hooks! {
    /// Installs the JIT's compile routes (the engine's `jit_routes`) and every lane handler, as
    /// `Vm::new` makes a runtime: a VM only restored at rest (`Vm::new_at_rest`) names neither.
    safe fn enable_jit => quench_layer_enable_jit() -> ();
    /// Releases a compiled body's code memory (the engine's code heap), as `CodeMemory` drops.
    safe fn drop_code_memory => quench_engine_drop_code_memory(memory: &mut engine_types::CodeMemory) -> ();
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

intl_hooks! {
    /// The Intl and Temporal natives of `TABLE_ROUTES`.
    fn intl_temporal_call => quench_layer_intl_temporal_call(vm: &mut Vm, p: &ResidualProgram, native: Native, this: Value, args: &[Value]) -> Result<Value, JsError>;
    /// The Intl and Temporal constructors of `construct_native_with_new_target`.
    fn intl_temporal_construct => quench_layer_intl_temporal_construct(vm: &mut Vm, p: &ResidualProgram, native: Native, args: &[Value], new_target: Value) -> Result<Value, JsError>;
    /// `Number.prototype.toLocaleString` and `BigInt.prototype.toLocaleString` with Intl.
    fn intl_format_primitive => quench_layer_intl_format_primitive(vm: &mut Vm, p: &ResidualProgram, value: Value, args: &[Value]) -> Result<Value, JsError>;
    /// Installs `Intl` on a realm's global object.
    fn install_intl_for_realm => quench_layer_install_intl_for_realm(vm: &mut Vm, p: &ResidualProgram, global: Value, object_prototype: Value) -> Result<(), JsError>;
    /// `Date.prototype.toLocale*String`.
    fn date_to_locale_string => quench_layer_date_to_locale_string(vm: &mut Vm, p: &ResidualProgram, native: Native, this: Value, args: &[Value]) -> Result<Value, JsError>;
    /// The realm's `Temporal.Instant` constructor.
    fn temporal_instant_constructor => quench_layer_temporal_instant_constructor(vm: &mut Vm, p: &ResidualProgram) -> Result<Value, JsError>;
    /// A `Temporal.Instant` at `epoch` nanoseconds.
    fn make_temporal_instant => quench_layer_make_temporal_instant(vm: &mut Vm, p: &ResidualProgram, epoch: i128, new_target: Value) -> Result<Value, JsError>;
    /// CanonicalizeLocaleList.
    fn canonical_locale_list => quench_layer_canonical_locale_list(vm: &mut Vm, p: &ResidualProgram, locales: Option<Value>) -> Result<Vec<String>, JsError>;
    /// The collation `String.prototype.localeCompare` compares with.
    fn locale_compare_collation => quench_layer_locale_compare_collation(vm: &mut Vm, p: &ResidualProgram, locales: Value, options: Value) -> Result<std::rc::Rc<intl_core::Collation>, JsError>;
    /// `%SegmentIteratorPrototype%.next`.
    fn intl_segment_iterator_next => quench_layer_intl_segment_iterator_next(vm: &mut Vm, p: &ResidualProgram, iterator: Value) -> Result<Value, JsError>;
}
