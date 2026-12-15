//! Node child-process conformance tests: error stacks.

use super::*;

const ERROR_CONSTRUCTORS_CAPTURE_STACK_AT_THE_NODE_OBSERVABLE_PHASE_SOURCE: &str = r#"
      function capture(Ctor) {
        const error = Ctor===AggregateError ? new Ctor([],'message') : new Ctor('message');
        const descriptor = Object.getOwnPropertyDescriptor(error,'stack');
        console.log(JSON.stringify([error.name,error.stack.includes('at capture'),
          descriptor.enumerable,descriptor.configurable,typeof descriptor.get,typeof descriptor.set]));
      }
      for(const Ctor of [Error,TypeError,RangeError,AggregateError]) capture(Ctor);
      Error.stackTraceLimit=5;
      const first=new Error({toString(){Error.stackTraceLimit=0;return 'x'}});
      console.log(first.stack.split('\n').length);
      Error.stackTraceLimit=5;
      const second=new Error('x',{get cause(){Error.stackTraceLimit=0;return 1}});
      console.log(second.stack.split('\n').length);
      Error.stackTraceLimit=5;
      const third=new AggregateError({[Symbol.iterator](){Error.stackTraceLimit=0;return [][Symbol.iterator]()}},'x');
      console.log(third.stack.split('\n').length>1);
      console.log(Object.getOwnPropertyDescriptor(Error.prototype,'stack')===undefined);
      let count=0;
      Error.prepareStackTrace=(error,sites)=>{count++;return {count,sites}};
      const cached=new Error;
      console.log(cached.stack===cached.stack,count);
      const accessor=Object.getOwnPropertyDescriptor(cached,'stack');
      for(const value of [123,null,undefined,{x:1}]) { cached.stack=value; console.log(cached.stack===value,typeof Object.getOwnPropertyDescriptor(cached,'stack').get); }
      console.log(accessor.get.call({}),accessor.get.call(null),accessor.set.call({},42));
      Error.stackTraceLimit=5;
      Error.prepareStackTrace=(error,sites)=>sites.slice(0,2).map(site=>[site.getFunctionName(),site.getThis()===undefined]);
      function outer(){return inner.call({x:1})}
      function inner(){'use strict';return new Error().stack}
      console.log(JSON.stringify(outer.call({x:2})));
      Error.prepareStackTrace=(error,sites)=>sites.map(site=>site.getFunctionName());
      function omitted(){const object={};Error.captureStackTrace(object,omitted);return object.stack}
      function caller(){return omitted()}
      console.log(caller().includes('caller'),caller().includes('omitted'));
      const missing={};Error.captureStackTrace(missing,function absent(){});console.log(missing.stack.length);
      const sharedA=Object.getOwnPropertyDescriptor(new Error,'stack');
      const sharedB=Object.getOwnPropertyDescriptor(new Error,'stack');
      console.log(sharedA.get===sharedB.get,sharedA.set===sharedB.set,sharedA.get.name,sharedA.set.name);
      delete Error.prepareStackTrace;
      for(const limit of [undefined,null,'5',NaN,-1,0,Infinity]) {
        Error.stackTraceLimit=limit;
        const error=new Error('limit');
        console.log(typeof error.stack,error.stack===undefined || error.stack.split('\n').length===1);
        error.stack=42;console.log(error.stack);
      }
      let reads=0;
      Object.defineProperty(Error,'stackTraceLimit',{configurable:true,get(){reads++;return 5}});
      console.log(new Error().stack,reads);
      Object.defineProperty(Error,'stackTraceLimit',{configurable:true,writable:true,value:5});
      const OriginalError=Error;
      OriginalError.prepareStackTrace=()=>123;
      globalThis.Error=function ReplacementError(){};
      console.log(new OriginalError().stack);
      globalThis.Error=OriginalError;


    "#;

#[test]
fn error_constructors_capture_stack_at_the_node_observable_phase() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                ERROR_CONSTRUCTORS_CAPTURE_STACK_AT_THE_NODE_OBSERVABLE_PHASE_SOURCE,
            ]);
        },
        Duration::from_secs(5),
    );
}
regression!(system_error_names_and_validation_match_node);
regression!(handled_exceptions_do_not_read_stack_or_coerce_thrown_values);
regression!(canceled_preconnect_write_matches_node_callback_error);
regression!(coded_argument_errors_preserve_prototype_shape_and_constant_code_rendering);
regression!(getter_stack_frames_preserve_original_names_and_inline_source_labels);
regression!(callsites_share_native_prototypes_and_supported_methods_preserve_descriptors_and_brands);
regression!(callsite_function_identity_obeys_strict_frame_visibility_and_ignores_name_getters);
regression!(callsite_method_names_follow_receiver_descriptors_without_getters_or_proxy_traps);

#[test]
fn callsite_type_names_and_constructor_flags_follow_actual_activation_and_receiver_identity() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-callsite-type-construction.js"),
        &[],
    );
}

#[test]
fn default_node_stack_policy_uses_real_coded_brands_and_system_errors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-node-error-stack-policy.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn callsite_columns_follow_member_parenthesized_and_constructor_call_syntax() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-callsite-call-columns.js"),
        &[],
    );
}

#[test]
fn optional_private_and_complex_call_columns_follow_actual_syntax_tokens() {
    for source in [
        include_str!("../../node-tests/test-optional-private-call-columns.js"),
        include_str!("../../node-tests/test-call-column-trivia.js"),
        include_str!("../../node-tests/test-complex-call-columns.js"),
        include_str!("../../node-tests/test-special-call-columns.js"),
    ] {
        compare_node_source_with_args(source, &[]);
    }
}

#[test]
fn property_reads_and_writes_capture_their_own_operation_positions() {
    for source in [
        include_str!("../../node-tests/test-property-access-columns.js"),
        include_str!("../../node-tests/test-assignment-access-columns.js"),
    ] {
        compare_node_source_with_args(source, &[]);
    }
}

#[test]
fn callsite_eval_classification_follows_compilation_origin_and_survives_escaped_closures() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-callsite-eval-origin.js"),
        &["--expose-gc"],
    );
}

#[test]
fn eval_uses_parsed_program_completion_grammar_and_original_source_positions() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-compiled-eval-source.js"),
        &[],
    );
}

#[test]
fn eval_call_sites_capture_original_compiling_callers_and_hide_absent_script_names() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-callsite-eval-origins.js"),
        &["--expose-gc"],
    );
}

#[test]
fn errors_reserve_native_stack_before_fields_and_capture_after_observable_conversions() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-error-stack-layout.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
