//! The b-jit stencil rows, compiled by `build.rs` with the toolchain's rustc into one object.
//! Every row is an `extern "rust-preserve-none"` function, and every successor is a guaranteed
//! tail call (`become`) through a hole (`HOLE_NEXT`, `HOLE_TAKEN`, `HOLE_EXIT0`); no row saves
//! or restores a register. The row ABI below is the register map, assigned by LLVM and never
//! named in a row: x86-64 frame r12, context r13, pinned ints r14, r15, rdi, rsi; AArch64 frame
//! x20, context x21, pinned ints x22..x25 (`CC_AArch64_Preserve_None` assigns x20..x28 first); pinned doubles xmm0..7 / d0..d7. `HOLE_V<n>` are
//! the value holes the stitcher patches (`words.rs` `hole_word!` says how each target spells one).
//! `build.rs` compiles this file once per shard, each appending
//! its own slice of the generated instances (one row per kind, places and speculation); the
//! target's fixed rows (`entry*.rs`) belong to the shard built with `--cfg fixed_rows`.
//! A shard of generated rows also names its family (`--cfg stencil_family`), and only that
//! family's modules are compiled, so its sources (and its cache key in `build.rs`) are its family's alone.
#![no_std]
#![feature(
    explicit_tail_calls,
    rust_preserve_none_cc,
    core_float_math,
    stmt_expr_attributes
)]
// `rustc_attrs`: `rustc_no_mir_inline` on a helper the flags would otherwise inline in MIR (wasm/conversion.rs).
#![feature(rustc_attrs)]
#![allow(incomplete_features, non_upper_case_globals, unused_imports)]
extern crate core as std;
/// The row's staged work's word, or the row leaves through exit 0 with nothing written.
macro_rules! need {
    ($s:expr, $e:expr) => {
        match $e {
            Some(v) => v,
            None => return Out::Exit($s),
        }
    };
}

/// Both ends of every row use these register banks, in this order.
macro_rules! row_abi {
    ($emit:ident $($args:tt)*) => {
        $emit! { [p0, p1, p2, p3] [f0, f1, f2, f3, f4, f5, f6, f7] $($args)* }
    };
}

macro_rules! row_entry {
    ([$($p:ident),+] [$($f:ident),+] $(#[$doc:meta])* $name:ident, $s:ident, $body:block) => {
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub unsafe extern "rust-preserve-none" fn $name(
            frame: usize, ctx: usize, $($p: usize,)+ $($f: f64,)+
        ) -> usize {
            unsafe {
                let $s = $crate::S { frame, ctx, p: [$($p),+], f: [$($f),+] };
                $body
            }
        }
    };
}

/// A fixed successor is a function symbol with the exact entry signature.
/// Only a computed regexp backtrack address needs a pointer conversion.
macro_rules! transfers {
    ([$($p:ident),+] [$($f:ident),+]) => {
        #[cfg(stencil_family = "regexp")]
        type Row = unsafe extern "rust-preserve-none" fn(
            frame: usize, ctx: usize, $($p: usize,)+ $($f: f64,)+
        ) -> usize;

        macro_rules! successor {
            ($hole:ident) => {
                unsafe extern "rust-preserve-none" {
                    fn $hole(frame: usize, ctx: usize, $($p: usize,)+ $($f: f64,)+) -> usize;
                }
            };
        }
        successor!(HOLE_NEXT);
        successor!(HOLE_TAKEN);
        successor!(HOLE_EXIT0);
        #[cfg(fixed_rows)]
        successor!(HOLE_EXIT1);

        macro_rules! go {
            ($target:expr, $state:expr) => {{
                let $crate::S { frame, ctx, p: [$($p),+], f: [$($f),+] } = $state;
                become $target(frame, ctx, $($p,)+ $($f,)+)
            }};
            ($out:expr) => {{
                // Numeric shards have many small rows. Unpack once before the
                // branch. Larger heap and Wasm rows optimize better per arm.
                #[cfg(stencil_family = "numeric")]
                {
                    let (way, $crate::S { frame, ctx, p: [$($p),+], f: [$($f),+] }) = $out.split();
                    route!(way, frame, ctx, $($p,)+ $($f),+)
                }
                #[cfg(not(stencil_family = "numeric"))]
                route!($out)
            }};
        }
    };
}
row_abi!(transfers);

#[cfg(any(fixed_rows, stencil_family = "call"))]
mod call_rows;
#[macro_use]
#[cfg(any(fixed_rows, stencil_family = "call"))]
mod direct_frame;
#[path = "heap_row_list.rs"]
mod heap_row_list;
#[macro_use]
#[path = "row_catalog.rs"]
mod row_catalog;
#[cfg(stencil_js)]
use codes::TYPED_KINDS;
#[cfg(stencil_js)]
pub mod codes;
#[cfg(all(fixed_rows, target_arch = "x86_64"))]
mod entry;
#[cfg(all(fixed_rows, target_arch = "aarch64"))]
#[path = "entry_a64.rs"]
mod entry;
#[cfg(stencil_js)]
mod facade;
#[cfg(stencil_family = "wasm")]
#[path = "../../quench-layout/src/float_layout.rs"]
mod float_layout;
#[cfg(stencil_js)]
pub mod layout;

/// A match on a constant enum can still instantiate every arm in rustc's discovery IR.
/// Check exhaustiveness once, then give monomorphization a constant boolean per arm so
/// an edit in one family only invalidates shards that actually use it.
macro_rules! dispatch_static {
    ($kind:expr, $($(#[$attr:meta])* $variant:pat => $row:expr,)+) => {{
        const { match $kind { $($(#[$attr])* $variant => (),)+ } }
        $( $(#[$attr])* if const { matches!($kind, $variant) } {
            return $row;
        })+
        unreachable!()
    }};
}

/// Every JS step needs the shared frame implementations. Each specialized
/// frame view follows the row family that constructs it.
macro_rules! modules {
    ($($name:ident),+ $(,)?) => { $(mod $name;)+ };
}

#[cfg(stencil_js)]
modules!(places, places_proof, stage);

#[cfg(any(
    stencil_family = "arith",
    stencil_family = "bitwise",
    stencil_family = "math",
    stencil_family = "relation",
    stencil_family = "staged",
))]
mod places_number;

#[cfg(stencil_family = "numeric")]
mod numeric;

#[cfg(stencil_family = "element")]
modules!(places_heap, places_view);
#[cfg(stencil_family = "element_read")]
mod element_rows;
#[cfg(stencil_family = "element_store")]
mod element_store_rows;
#[cfg(stencil_family = "array")]
mod array_rows;

#[cfg(stencil_family = "heap")]
modules!(
    environment_rows, heap_rows, key_rows, name_rows, places_environment,
    places_names, site_rows,
);
#[cfg(stencil_family = "ic")]
mod ic_rows;
#[cfg(stencil_family = "ic_store")]
mod ic_store_rows;
#[cfg(stencil_family = "known")]
mod known_rows;
#[cfg(any(stencil_family = "ic", stencil_family = "ic_store", stencil_family = "known"))]
mod ic_chain;
#[cfg(any(stencil_family = "heap", stencil_family = "ic", stencil_family = "ic_store", stencil_family = "known"))]
mod places_property;

#[cfg(stencil_family = "staged")]
mod staged_rows;

#[path = "../../quench-stack/src/projection.rs"]
pub(crate) mod projection;
#[cfg(stencil_js)]
pub mod row_names;
#[cfg(stencil_js)]
pub mod site_bits;
#[cfg(stencil_js)]
#[path = "../../quench-runtime/src/staged/composition.rs"]
mod composition;
#[cfg(not(stencil_family = "regexp"))]
mod wasm;
#[cfg(not(stencil_family = "regexp"))]
#[path = "staged_root.rs"]
mod staged;
/// The status of a Wasm call past the context's stack limit (its first word), which the entry
/// returns before it touches the stack, as the u-jit's entry does.
#[cfg(all(
    fixed_rows,
    any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", not(target_vendor = "apple"))
    )
))]
pub(crate) const EXHAUSTED: u32 = match crate::WasmTrap::CallStackExhausted.compiled_status() {
    Some(status) => status,
    None => 0,
};
#[cfg(all(fixed_rows, target_arch = "x86_64"))]
mod wasm_entry;
#[cfg(all(fixed_rows, target_arch = "aarch64", not(target_vendor = "apple")))]
#[path = "wasm_entry_a64.rs"]
mod wasm_entry;
#[cfg(stencil_family = "wasm")]
#[macro_use]
#[path = "../../quench-runtime/src/staged/wasm_lists.rs"]
mod wasm_lists;
#[cfg(stencil_family = "wasm")]
mod wasm_kinds;
#[cfg(stencil_family = "wasm")]
mod wasm_layout;
#[cfg(stencil_family = "wasm")]
mod wasm_rows;
// The regexp rows (`regexp_rows.rs`): their own family, with their entry and leave routines.
#[cfg(all(stencil_family = "regexp", target_arch = "x86_64"))]
mod regexp_entry;
#[cfg(stencil_family = "regexp")]
pub mod regexp_layout;
#[cfg(stencil_family = "regexp")]
mod regexp_rows;
#[cfg(stencil_family = "regexp")]
mod regexp_stage;
mod words;
#[cfg(stencil_js)]
pub(crate) use facade::{
    Value, ValueType, bytecode, float_layout, heap, operations, typed_ir, units, value, value_vec,
    vm,
};
#[cfg(not(stencil_family = "regexp"))]
pub(crate) use wasm::{WasmTrap, WasmType};

use words::{Out, S};

/// Exit row `exit_here`: leaves through EXIT0 with every register as it came, so the exit stub writes the live
/// pinned registers back: the lowering of an instruction whose operation only the interpreter runs.
#[cfg(fixed_rows)]
row_abi!(row_entry exit_here, s, { go!(HOLE_EXIT0, s) });

/// Select a direct successor while its address is still a patchable symbol.
/// The payload is either the whole state or unit with the banks already bound.
macro_rules! route {
    ($out:expr $(, $reg:ident)*) => {
        match $out {
            Out::Next(s) => route!(@send HOLE_NEXT, s $(, $reg)*),
            #[cfg(not(stencil_linear))]
            Out::Taken(s) => route!(@send HOLE_TAKEN, s $(, $reg)*),
            Out::Exit(s) => {
                core::hint::cold_path();
                route!(@send HOLE_EXIT0, s $(, $reg)*)
            }
        }
    };
    (@send $target:ident, $s:ident) => { go!($target, $s) };
    (@send $target:ident, $s:ident, $($reg:ident),+) => {{
        let () = $s;
        become $target($($reg),+)
    }};
}

/// The pinned register state flows only along NEXT. The planner admits a chain
/// only when its intermediate writes are dead at the common exit PC and its
/// hole roles are disjoint. A single row uses the same projection.
macro_rules! stencil_row {
    ($name:ident, $s:ident, $($row:expr),+ $(,)?) => {
        row_abi!(row_entry $name, $s, {
            go!(specialize_rows!(Out::Next($s) => $($row),+))
        });
    };
}

macro_rules! wasm_row {
    ($name:ident, $k:expr, $op:expr, $w:expr, $shape:expr) => {
        row_abi!(row_entry $name, s, {
            go!(wasm_rows::run::<{ $k }, { $op }, { $w }, { $shape }>(s))
        });
    };
}

/// A regexp row: its way on is the next or taken row, the backtrack row (exit 0), or a row by its
/// address (`regexp_stage::Way::Jump`).
macro_rules! regexp_row {
    ($name:ident, $k:expr, $a:expr, $b:expr) => {
        row_abi!(row_entry $name, s, {
            match regexp_rows::row::<{ $k }, { $a }, { $b }>(s) {
                regexp_stage::Way::Next(s) => go!(HOLE_NEXT, s),
                regexp_stage::Way::Taken(s) => go!(HOLE_TAKEN, s),
                regexp_stage::Way::Fail(s) => go!(HOLE_EXIT0, s),
                regexp_stage::Way::Jump(s, address) => {
                    let next: Row = core::mem::transmute(address);
                    go!(next, s)
                }
            }
        });
    };
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

include!(env!("QUENCH_STENCIL_INSTANCES"));
