//! The Intl layer's entry points in a build with the `intl` feature off. The core always links
//! them through `quench_runtime::vm::layer_hooks`, so this build defines each under the same
//! symbol and signature (derived from `quench_runtime::for_each_intl_hook`) and refuses the Intl
//! and Temporal behaviours with a `TypeError`; installing `Intl` on a realm is a no-op, so a
//! program that never names it sees no difference.

use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::for_each_intl_hook;
use quench_runtime::vm::Vm;
use quench_runtime::vm::error::JsError;

fn unavailable(vm: &mut Vm, p: &ResidualProgram) -> JsError {
    vm.type_error(p, "Intl is unavailable in this build".into())
}

/// The result of an entry in this build: installing `Intl` is a no-op, every other entry refuses.
macro_rules! unavailable_result {
    (install_intl_for_realm, $vm:ident, $p:ident) => {{
        let _ = ($vm, $p);
        Ok(())
    }};
    ($name:ident, $vm:ident, $p:ident) => {
        Err(unavailable($vm, $p))
    };
}

macro_rules! define_stubs {
    ($($(#[$meta:meta])* fn $name:ident($vm:ident: $vm_ty:ty, $p:ident: $p_ty:ty $(, $arg:ident: $ty:ty)*) -> Result<$ok:ty, $err:ty> => $symbol:ident;)*) => {
        $(
            $(#[$meta])*
            #[unsafe(no_mangle)]
            pub fn $symbol($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, $err> {
                $(let _ = $arg;)*
                unavailable_result!($name, $vm, $p)
            }
        )*
    };
}

for_each_intl_hook!(define_stubs);
