//! Node child-process conformance tests: buffer mutation.

use super::*;

#[test]
fn typed_array_fill_matches_node_bytes_coercion_and_live_view_ranges() {
    const SOURCE: &str = r#"
const result=[];
for(const Ctor of [Uint8Array,Uint8ClampedArray,Int8Array,Uint16Array,Int16Array,Uint32Array,Int32Array,Float16Array,Float32Array,Float64Array])for(const value of [0,-0,1.5,257,-257,Infinity,NaN]){const whole=new Ctor(5),view=whole.subarray(1,4);const returned=view.fill(value,-2);result.push([Ctor.name,String(value),returned===view,Array.from(new Uint8Array(whole.buffer))]);}
for(const Ctor of [BigInt64Array,BigUint64Array])for(const value of [0n,-1n,(2n**70n)+17n,-(2n**70n)-17n]){const whole=new Ctor(4),view=whole.subarray(1,3);view.fill(value);result.push([Ctor.name,String(value),Array.from(new Uint8Array(whole.buffer))]);}
const trace=[],buffer=new ArrayBuffer(8,{maxByteLength:16}),tracking=new Uint8Array(buffer);tracking.fill({valueOf(){trace.push('value');return 7}},{valueOf(){trace.push('start');buffer.resize(3);return 1}},{valueOf(){trace.push('end');buffer.resize(6);return 5}});result.push(trace,Array.from(tracking));
const fixedBuffer=new ArrayBuffer(8,{maxByteLength:16}),fixed=new Uint8Array(fixedBuffer,2,4);try{fixed.fill(9,{valueOf(){fixedBuffer.resize(3);return 0}})}catch(error){result.push(error.name,fixed.length)}
const shared=new Uint16Array(new SharedArrayBuffer(8));shared.fill(0x4444,1,3);result.push(Array.from(shared));
console.log(JSON.stringify(result));
"#;
    let observations = compare_node_source_within(SOURCE, &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}
regression!(native_buffer_backing_getters_preserve_descriptors_membership_and_original_hooks);
regression!(native_buffer_bigint_methods_preserve_layout_original_hooks_errors_and_aliases);
regression!(native_buffer_swaps_preserve_generic_views_thresholds_aliases_and_backing_identity);
regression!(native_buffer_fill_preserves_overloads_views_ranges_coercions_and_overlap);
regression!(native_buffer_binding_fill_preserves_statuses_indices_and_shared_byte_policy);
regression!(native_buffer_inspection_preserves_aliases_limits_properties_and_constructor_errors);
regression!(native_binary_inspection_preserves_view_layouts_backing_and_detached_state);
regression!(native_buffer_static_comparison_preserves_brands_detachment_metadata_and_byte_order);
regression!(typed_array_base_method_receiver_failures_match_node);
