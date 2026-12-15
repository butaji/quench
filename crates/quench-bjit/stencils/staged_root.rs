// Every family shares the frame ABI. Only JS and Wasm implement the scalar machine.
#[path = "../../quench-runtime/src/staged/frame.rs"]
pub(crate) mod frame;

#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/int_math.rs"]
pub(crate) mod int_math;
// The Wasm rows' machine layer: the staged Wasm rules and the concrete machine they run on, so a
// Wasm stencil is the interpreter's own rule compiled by rustc.
#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/machine.rs"]
pub(crate) mod machine;
#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/wasm.rs"]
pub(crate) mod wasm;
#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/wasm_concrete.rs"]
pub(crate) mod wasm_concrete;
#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/wasm_float.rs"]
pub(crate) mod wasm_float;
#[cfg(any(fixed_rows, stencil_family = "wasm"))]
#[path = "../../quench-runtime/src/staged/wasm_call.rs"]
#[allow(dead_code)]
pub(crate) mod wasm_call;
#[cfg(any(fixed_rows, stencil_family = "wasm"))]
#[path = "../../quench-runtime/src/staged/wasm_instance.rs"]
#[allow(dead_code)]
pub(crate) mod wasm_instance;
#[cfg(any(fixed_rows, stencil_family = "wasm"))]
#[path = "../../quench-runtime/src/staged/wasm_access_check.rs"]
pub(crate) mod wasm_access_check;
#[cfg(any(fixed_rows, stencil_family = "wasm"))]
#[path = "../../quench-runtime/src/staged/wasm_memory.rs"]
pub(crate) mod wasm_memory;
#[cfg(stencil_family = "wasm")]
#[path = "../../quench-runtime/src/staged/wasm_memory_vector.rs"]
pub(crate) mod wasm_memory_vector;
#[cfg(any(fixed_rows, stencil_family = "wasm"))]
#[path = "../../quench-runtime/src/staged/wasm_roots.rs"]
pub(crate) mod wasm_roots;
#[cfg(not(stencil_family = "regexp"))]
#[path = "../../quench-runtime/src/staged/wasm_scalar_lists.rs"]
pub(crate) mod wasm_scalar_lists;
#[cfg(stencil_family = "wasm")]
pub(crate) use crate::wasm_lists;
#[cfg(stencil_family = "wasm")]
#[path = "../../quench-runtime/src/staged/wasm_simd_lanes.rs"]
pub(crate) mod wasm_simd_lanes;
#[cfg(stencil_family = "wasm")]
#[path = "../../quench-runtime/src/staged/wasm_simd_rules.rs"]
pub(crate) mod wasm_simd_rules;

#[cfg(not(any(stencil_family = "wasm", stencil_family = "regexp")))]
include!("staged.rs");
