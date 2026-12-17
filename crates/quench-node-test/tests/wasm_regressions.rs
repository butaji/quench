//! WebAssembly JS-API regressions, each compared with Node.

mod support;

#[macro_use]
#[path = "support/fixture.rs"]
mod fixture;
use support::matches_node as run_regression;

// (module (import "env" "log" (func (param i32))) (memory (export "memory") 1 10)
//   (global (export "g") (mut i32) (i32.const 7)) and exports add, store, callLog, grow,
//   i64add, fmul and trap over those resources.
regression!(webassembly_namespace_links_converts_and_shares_memory_like_node);

// (module (memory (export "mem") 0 1)
//   (func (export "pair") (param i32 i32) (result i32)
//     local.get 0 i32.load offset=4 local.set 0
//     local.get 1 i32.load offset=4 local.set 1
//     local.get 0 local.get 1 i32.sub))
regression!(webassembly_paired_loads_check_both_addresses_after_growth);

// (module (memory (export "mem") 0 1)
//   (func (export "pair") (param i32 i32) (result i32)
//     local.get 0 v128.load offset=4 local.get 1 v128.load offset=4
//     i32x4.sub i32x4.extract_lane 0))
regression!(webassembly_paired_vector_loads_check_full_width_after_growth);

// (module (memory 1)
//   (func (export "flip") (param i32) (result i32)
//     i32.const 0 local.get 0 i32.store
//     i32.const 4 i32.const 0 f32.load f32.neg f32.store
//     i32.const 4 i32.load))
regression!(webassembly_paired_scalar_reads_preserve_payloads);

// Exported, constructed and `JSTag` tags are all `WebAssembly.Tag` objects: .NET's runtime
// asserts that of its module's exported `__cpp_exception` tag.
// (module (tag (export "t") (param i32)))
regression!(webassembly_tags_are_tag_objects_like_node);

// (module (func "i31" (result i31ref) (ref.i31 -5)) (func "wide" (result anyref)
//   (ref.i31 0x7fffffff)) (func "nullAny" (result anyref)) (func "nullNone" (result nullref))
//   (func "host" (param externref) (result anyref) (any.convert_extern))
//   (func "pair" (result anyref i32) (ref.i31 7) 1) (global "g" anyref (ref.i31 3)))
regression!(webassembly_internal_references_reach_javascript_like_node);

// (module (type $s (struct (field i32))) (func "st" (result anyref) (struct.new $s 1))
//   (func "back" (param externref) (result i32) (ref.test (ref $s) (any.convert_extern))))
regression!(webassembly_gc_objects_are_opaque_exotic_objects_like_node);

// Exports taking anyref, eqref, i31ref, structref, (ref null $s), (ref $s) and nullref;
// anyref and (ref null $s) globals and tables; imports returning anyref and (ref null $s);
// and the JS API's reference type names for WebAssembly.Global and WebAssembly.Table.
regression!(webassembly_values_enter_reference_types_like_node);

// A Wasm export called from a lane's frameless activations runs beside them
// (`Native::runs_beside_activations`): its results, the stack its JavaScript import observes
// (the activations, then frames, in order), and its trap are a frame-stack call's. The
// trap's `RuntimeError` names the JavaScript callers it left, not the frame that caught it.
regression!(wasm_export_calls_beside_frameless_activations_report_like_node);

// A shared memory's plain loads and stores address its bytes in place, in the lane and in
// compiled code, before and after the memory grows, and agree with its JavaScript views and
// atomics.
// (module (import "env" "mem" (memory 1 4 shared))
//   (func (export "sum") (param i32) (result i32)) sums the first n i32s,
//   (func (export "put") (param i32 i32)) and (func (export "get") (param i32) (result i32)).
regression!(shared_memory_accesses_agree_with_views_across_growth_like_node);

// JavaScript's calls of Wasm exports from the lane: results, coercions, traps, exceptions in
// both directions, reentrancy and memory growth match Node's. The runner executes the default
// execution mode only.
regression!(exports_called_from_javascript_match_node);
