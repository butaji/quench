//! Node child-process conformance tests: error stacks.

use super::*;

#[test]
fn error_constructors_capture_stack_at_the_node_observable_phase() {
    let source = r#"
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
    let directory = tempfile::tempdir().unwrap();
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.current_dir(directory.path()).args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn system_error_names_and_validation_match_node() {
    let source = r#"const {getSystemErrorName}=require('util');
const numbers=[...Array.from({length:140},(_,i)=>-i-1),...Array.from({length:16},(_,i)=>-3000-i),-4094,-4095,-99999];
const result=numbers.map(value=>[value,getSystemErrorName(value)]);
for(const value of [0,1,1.5,-1.5,NaN,-Infinity,undefined,'x',-0,-9007199254740992,-1e100]){
 try{result.push(['invalid',getSystemErrorName(value)])}catch(error){result.push(['invalid',error.name,error.code,error.message])}
}
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn handled_exceptions_do_not_read_stack_or_coerce_thrown_values() {
    let source = r#"
      let reads=0,coercions=0;
      const marker={get message(){reads++;throw 1},toString(){coercions++;throw 2}};
      try{throw marker}catch(error){console.log(error===marker,reads,coercions)}
      const error=new Error('handled');
      Object.defineProperty(error,'stack',{get(){reads++;throw 3}});
      error.toString=()=>{coercions++;throw 4};
      process.on('uncaughtException',value=>console.log(value===error,reads,coercions));
      process.nextTick(()=>{throw error});
    "#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn canceled_preconnect_write_matches_node_callback_error() {
    let source = r#"const net=require('net');const result=[];
const server=net.createServer(socket=>socket.destroy()).listen(0,()=>{
 const socket=net.connect(server.address().port);const marker=new Error('destroy marker');
 let calls=0;
 socket.on('error',error=>result.push(['event',error===marker]));
 socket.write('abc',error=>{calls++;result.push(['callback',calls,error.name,error.code,error.message,Object.keys(error)]);});
 socket.destroy(marker);server.close();
});process.on('exit',()=>console.log(JSON.stringify(result.map(value=>JSON.stringify(value)).sort())));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn coded_argument_errors_preserve_prototype_shape_and_constant_code_rendering() {
    const SOURCE: &str = r#"
const {getEventListeners}=require('events'),assert=require('assert');
let first,second;try{getEventListeners('INVALID_EMITTER')}catch(error){first=error}try{getEventListeners(42)}catch(error){second=error}
assert(first instanceof TypeError);assert.strictEqual(first.constructor,TypeError);
const prototype=Object.getPrototypeOf(first),symbol=Object.getOwnPropertySymbols(prototype)[0];
const result=[first.name,first.code,first.message,String(first),Reflect.ownKeys(first),
 prototype===Object.getPrototypeOf(second),prototype===TypeError.prototype,
 Reflect.ownKeys(prototype).map(key=>typeof key==='symbol'?key.description:key),
 prototype[symbol],first.toString.name,first.toString.length,Object.hasOwn(first.toString,'prototype')];
for(const name of ['code','message']){const d=Object.getOwnPropertyDescriptor(first,name);result.push([d.writable,d.enumerable,d.configurable])}
first.code='changed';result.push(String(first));
result.push(first.toString.call({name:'Custom',message:'marker',get code(){throw 'code must be captured'}}));
const marker={};assert.throws(()=>first.toString.call({get name(){throw marker}}),error=>error===marker);
console.log(JSON.stringify(result));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn getter_stack_frames_preserve_original_names_and_inline_source_labels() {
    compare_node_source_with_args(
        r#"
const saved=Error.prepareStackTrace;Error.prepareStackTrace=(_,frames)=>frames.slice(0,2).map(f=>[f.getFunctionName(),f.getFileName()]);
const object={get x(){return new Error('getter').stack}},getter=Object.getOwnPropertyDescriptor(object,'x').get;Object.defineProperty(getter,'name',{value:'changed getter'});
function invoke(value){return value.x}try{console.log(JSON.stringify(invoke(object)))}finally{Error.prepareStackTrace=saved}
"#,
        &[],
    );
}

#[test]
fn callsites_share_native_prototypes_and_supported_methods_preserve_descriptors_and_brands() {
    compare_node_source_with_args(
        r#"
Error.prepareStackTrace=(_,frames)=>frames;function Frame(){return new Error};const first=Frame().stack,second=Frame().stack,site=first[0],proto=Object.getPrototypeOf(site),C=proto.constructor,out=[];
const methods=['getColumnNumber','getEvalOrigin','getFileName','getFunctionName','getLineNumber','getMethodName','getThis','getTypeName','isConstructor','isEval','isNative','toString'];
out.push(Reflect.ownKeys(site),Object.getPrototypeOf(first[1])===proto,Object.getPrototypeOf(second[0])===proto,C.name,C.length,Function.prototype.toString.call(C),Object.getOwnPropertyDescriptor(C,'prototype'),Object.getOwnPropertyDescriptor(proto,'constructor'));
for(const key of methods){const f=proto[key];out.push([key,f.name,f.length,Function.prototype.toString.call(f),Object.getOwnPropertyDescriptor(proto,key)]);}
for(const value of [undefined,null,1,'x',true,Symbol('s'),1n,{},()=>{},proto,new Proxy({}, {})])try{proto.getFileName.call(value)}catch(e){out.push([e.name,e.message])}
for(const invoke of [()=>C(),()=>new C])try{invoke()}catch(e){out.push([e.name,e.message])}
const get=require('internal/test/binding').internalBinding('util').getConstructorName;out.push(get(site));Object.defineProperty(C,'name',{value:'Changed'});proto.constructor=null;out.push(get(site));
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn callsite_function_identity_obeys_strict_frame_visibility_and_ignores_name_getters() {
    compare_node_source_with_args(
        r#"
Error.prepareStackTrace=(_,frames)=>frames;
function Loose(){return new Error}
function Strict(){'use strict';return Loose()}
function StrictLeaf(){'use strict';return new Error}
function Outer(){return StrictLeaf()}
const out=[];
for(const [invoke,expected] of [[Loose,[Loose]],[Strict,[Loose,Strict]],[Outer,[StrictLeaf,Outer]]]){
 const sites=invoke().stack;out.push(sites.slice(0,expected.length).map((site,index)=>[site.getFunction()===expected[index],site.getFunction()===undefined,site.getThis()===undefined]));
}
const site=Loose().stack[0];Object.defineProperty(Loose,'name',{get(){throw Error('name getter')}});out.push(site.getFunction()===Loose);
const method=Object.getPrototypeOf(site).getFunction;out.push(method.name,method.length,Function.prototype.toString.call(method),Object.getOwnPropertyDescriptor(Object.getPrototypeOf(site),'getFunction'));
for(const receiver of [{},undefined])try{method.call(receiver)}catch(e){out.push([e.name,e.message])}
console.log(JSON.stringify(out));
"#,
        &[],
    );
}

#[test]
fn callsite_method_names_follow_receiver_descriptors_without_getters_or_proxy_traps() {
    compare_node_source_with_args(
        r#"
Error.prepareStackTrace=(_,frames)=>frames[0];function Original(){return new Error().stack}
const out=[];
for(const object of [{Original},{renamed:Original},{a:Original,b:Original},Object.create({inherited:Original}),Object.defineProperty({},'hidden',{value:Original}),{0:Original},Object.defineProperty({},'Original',{value:Original})]){
 const key=Reflect.ownKeys(object)[0]??'inherited';const site=object[key]();out.push([key,site.getFunctionName(),site.getMethodName()]);
}
const strict={go:function Named(){'use strict';return new Error().stack}};out.push(strict.go().getMethodName());
const object={get value(){return new Error().stack}};out.push(object.value.getMethodName());
let calls=0;const proxy=new Proxy({alias:Original},{get(){calls++;throw Error('trap')},ownKeys(){calls++;throw Error('keys')},getPrototypeOf(){calls++;throw Error('prototype')}});out.push(Original.call(proxy).getMethodName(),calls);
const changing={old:Original};const site=changing.old();delete changing.old;changing.new=Original;out.push(site.getMethodName());
Object.defineProperty(Original,'name',{get(){calls++;throw Error('function name')}});out.push(site.getMethodName(),calls);
const wide={'\ud800':Original};out.push(wide['\ud800']().getMethodName());
const numeric={0(){return new Error().stack}};out.push(numeric[0]().getMethodName());
console.log(JSON.stringify(out));
"#,
        &[],
    );
}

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
