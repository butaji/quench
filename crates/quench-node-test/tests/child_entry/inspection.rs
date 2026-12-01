//! Node child-process conformance tests: inspection.

use super::*;

#[test]
fn util_type_predicates_match_node_internal_brands() {
    let source = r#"
      const types = require('util').types;
      const names = ['isDate','isRegExp','isNativeError','isPromise','isMap','isSet',
        'isWeakMap','isWeakSet','isProxy','isArrayBuffer','isSharedArrayBuffer',
        'isAnyArrayBuffer','isDataView','isTypedArray','isArrayBufferView',
        'isArgumentsObject','isUint8Array','isUint8ClampedArray','isUint16Array',
        'isUint32Array','isInt8Array','isInt16Array','isInt32Array','isBigInt64Array',
        'isBigUint64Array','isFloat16Array','isFloat32Array','isFloat64Array',
        'isAsyncFunction','isGeneratorFunction','isGeneratorObject','isMapIterator',
        'isSetIterator','isModuleNamespaceObject','isBooleanObject','isNumberObject',
        'isStringObject','isSymbolObject','isBigIntObject','isBoxedPrimitive'];
      const buffer = new ArrayBuffer(8);
      const revoked = Proxy.revocable({}, {}); revoked.revoke();
      const values = [undefined,null,1,'x',{},new Date(),Object.create(Date.prototype),
        /x/,new Error(),Promise.resolve(),new Map(),new Set(),new WeakMap(),new WeakSet(),
        new Proxy(new Date(),{}),revoked.proxy,buffer,new SharedArrayBuffer(8),
        new DataView(buffer),(function(){return arguments})(),
        new Uint8Array(),new Uint8ClampedArray(),new Uint16Array(),new Uint32Array(),
        new Int8Array(),new Int16Array(),new Int32Array(),new BigInt64Array(),
        new BigUint64Array(),new Float16Array(),new Float32Array(),new Float64Array(),
        require('vm').runInNewContext('new Date()'),
        {get [Symbol.toStringTag](){throw Error('must not read tag')}},
        async function(){},function*(){},async function*(){},
        (function*(){})(),(async function*(){})(),new Map().keys(),new Map().values(),
        new Map().entries(),new Set().values(),new Set().entries(),
        Object(true),Object(2),Object('x'),Object(Symbol()),Object(2n),
        Object.create(Number.prototype),new Proxy(Object(2),{}),
        require('vm').runInNewContext('Object(2)')];
      console.log(JSON.stringify(names.map(name => [name,types[name].name,
        types[name].length,values.map(value=>types[name](value))])));
      console.log(require('util/types')===types);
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
fn deep_comparison_modes_match_node_values_keys_and_prototypes() {
    let source = r#"
      const assert = require('assert'), util = require('util');
      const symbol = Symbol();
      class A { constructor(){this.x=1} } class B { constructor(){this.x=1} }
      const a={x:1},b={x:1};a.self=a;b.self=b;
      const bytes = value => new Uint8Array(value).buffer;
      const cases = [[new Date(1),new Date(2)],[new Date(NaN),new Date(NaN)],
        [Object(1),Object(2)],[Object(0),Object(-0)],[Object(NaN),Object(NaN)],
        [/a/g,/b/g],[/a/g,/a/g],[new Error('a'),new Error('b')],
        [new Error('a'),new Error('a',{cause:undefined})],
        [new Map([[{x:1},2]]),new Map([[{x:1},2]])],
        [new Map([[1,2]]),new Map([[1,3]])],
        [new Set([{x:1},2]),new Set([2,{x:1}])],
        [new Set([1]),new Set([2])],[new WeakMap(),new WeakMap()],
        [Promise.resolve(1),Promise.resolve(1)],
        [new Uint8Array([1,2]),new Uint8Array([1,3])],
        [new Uint8Array([1,2]),new Uint16Array([513])],
        [new Float32Array([0]),new Float32Array([-0])],
        [new Float64Array([NaN]),new Float64Array([NaN])],
        [bytes([1,2]),bytes([1,3])],
        [new DataView(bytes([1,2])),new DataView(bytes([1,3]))],
        [new URL('http://foo'),new URL('http://bar')],[new URL('http://foo'),new URL('http://foo')],
        [1,'1'],[NaN,NaN],[0,-0],[1n,1],[Symbol(),Symbol()],
        [()=>{},()=>{}],[new A(),new B()],[a,b],[new Array(1),new Array(2)],
        [[,],[undefined]],[[,],[,]], [{[symbol]:1},{[symbol]:2}],
        [{[symbol]:1},{[Symbol()]:1}], [{x:1},{x:'1'}],
        [Object.defineProperty({x:1},symbol,{value:2}),{x:1}]];
      function outcome(fn){try{fn();return true}catch(error){return error.code}}
      console.log(JSON.stringify(cases.map(([a,b]) => [
        outcome(()=>assert.deepEqual(a,b)),outcome(()=>assert.notDeepEqual(a,b)),
        outcome(()=>assert.deepStrictEqual(a,b)),outcome(()=>assert.notDeepStrictEqual(a,b)),
        util.isDeepStrictEqual(a,b),util.isDeepStrictEqual(a,b,true)])));
      console.log(JSON.stringify([
        [new Error('a'),new Error('a',{cause:undefined})],
        [new Error('a',{cause:1}),new Error()],
        [{x:1,y:2},{x:1}], [{x:1},{x:1,y:2}],
        [[1,2,3],[1,3]], [[,1,,2],[,1,1]], [[,1,,2],[,1,2]],
        [[undefined],[,]], [[,],[undefined]], [[1,2],[2,1]],
        [new Uint8Array([1,2,3]),new Uint8Array([1,3])],
        [new Set([{x:1,y:2},3]),new Set([{x:1}])],
        [new Map([[{x:1,y:2},{a:1,b:2}]]),new Map([[{x:1},{a:1}]])]
      ].map(([a,b])=>outcome(()=>assert.partialDeepStrictEqual(a,b)))));
      console.log(JSON.stringify(['equal','notEqual','deepEqual','notDeepEqual'].map(name=>outcome(()=>assert[name]()))));
      console.log(outcome(()=>assert.equal(NaN,NaN)),util.isDeepStrictEqual());
      Object.keys=Object.getOwnPropertySymbols=Object.getPrototypeOf=Array.isArray=()=>{throw Error('patched')};
      console.log(outcome(()=>assert.deepStrictEqual({x:1},{x:1})),
        outcome(()=>assert.deepStrictEqual([1],[1])));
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
fn primitive_constructor_names_descriptors_and_prototype_aliases_match_node() {
    const SOURCE: &str = r#"
const result=[];
for(const constructor of [Number,String]){
 const descriptor=Object.getOwnPropertyDescriptor(constructor,'name');
 result.push([constructor.name,constructor.prototype.constructor===constructor,descriptor.value,descriptor.writable,descriptor.enumerable,descriptor.configurable]);
}
result.push((42).constructor.name,'value'.constructor.name,new Number(1).constructor.name,new String('x').constructor.name);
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
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn internal_inspect_retains_canonical_identity_when_public_alias_changes() {
    const SOURCE: &str = r#"
const EE=require('events'),util=require('util'),original=util.inspect,result=[],calls=[];
const emitter=new EE();emitter.setMaxListeners(1);emitter[Symbol.for('nodejs.util.inspect.custom')]=function(depth,options,fn){calls.push([this===emitter,depth,options.depth,fn===original]);return 'owned'};
util.inspect=()=>{throw new Error('public inspector replaced')};
process.emitWarning=warning=>result.push([warning.name,warning.message,warning.emitter===emitter,warning.type,warning.count]);emitter.on('x',()=>{}).on('x',()=>{});
const errorValue={};errorValue[Symbol.for('nodejs.util.inspect.custom')]=function(depth,options,fn){calls.push([depth,fn===original]);return 'payload'};try{new EE().emit('error',errorValue)}catch(error){result.push([error.code,error.message,error.context===errorValue])}
console.log(JSON.stringify({result,calls}));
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
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
fn inspect_shallow_null_prototype_records_preserve_empty_hidden_and_symbol_keys() {
    compare_node_stream_source(
        r#"
const u=require('util'),out=[],empty=Object.create(null),visible=Object.assign(Object.create(null),{a:1}),hidden=Object.create(null),symbol=Object.create(null),hiddenSymbol=Object.create(null);
Object.defineProperty(hidden,'x',{value:1});symbol[Symbol('x')]=1;Object.defineProperty(hiddenSymbol,Symbol('x'),{value:1});
for(const value of [empty,visible,hidden,symbol,hiddenSymbol])for(const depth of [-2,-1])for(const showHidden of [false,true])out.push(u.inspect(value,{depth,showHidden}));
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_util_extend_preserves_reverse_copy_effects_metadata_errors_and_deprecation() {
    compare_node_stream_source(
        r#"
const u=require('util'),f=u._extend,out=[],marker={},events=[],original=process.emitWarning;
process.emitWarning=function(...args){events.push(['warning',...args.map(x=>typeof x==='function'?[x.name,x.length]:x)])};
function check(tag,fn){events.length=0;try{out.push([tag,'ok',fn(),events.slice()])}catch(e){out.push([tag,e.name,e.code,e.message,e===marker,events.slice()])}}
check('metadata',()=>{const d=Object.getOwnPropertyDescriptor(u,'_extend'),p=Object.getPrototypeOf(f);return [f.name,f.length,Object.hasOwn(f,'prototype'),p.name,p.length,f.prototype===p.prototype,d.writable,d.enumerable,d.configurable]});
check('no-deprecation',()=>{process.noDeprecation=true;const result=f({},{});delete process.noDeprecation;return result});check('warning-first',()=>f({},{}));check('warning-once',()=>f({},{}));check('shared-warning-code',()=>u.deprecate(()=>42,'duplicate','DEP0060')());
for(const source of [undefined,null,false,1,'abc',Symbol('s'),1n,()=>{},[],[1,2],new Uint8Array([3,4]),Object('ab'),{x:1}])check(['source',typeof source,String(source)],()=>{const target={};return [f(target,source)===target,target]});
for(const target of [undefined,null,false,1,'abc',Symbol('t'),1n,{},Object.preventExtensions({}),Object.freeze({x:0})])check(['target',typeof target,String(target)],()=>f(target,{x:1}));
check('reverse',()=>{const target={};const source={get a(){events.push('a');return 1},get b(){events.push('b');return 2}};return [f(target,source)===target,Object.keys(target)]});
check('snapshot',()=>{const source={a:1,get b(){events.push('b');delete source.a;source.c=3;return 2}};return f({},source)});
check('symbols',()=>{const source={x:1,[Symbol('key')]:2};Object.defineProperty(source,'hidden',{value:3});return Reflect.ownKeys(f({},source))});
check('setters',()=>{const target={set a(v){events.push(['a',this===target,v])},set b(v){events.push(['b',this===target,v])}};return f(target,{a:1,b:2})===target});
check('getter-throws',()=>f({},{get a(){events.push('get');throw marker}}));
check('setter-throws',()=>f({set a(v){events.push('set');throw marker}},{a:1}));
check('proxy',()=>{const source=new Proxy({a:1,b:2},{ownKeys(t){events.push('keys');return ['a','b']},getOwnPropertyDescriptor(t,k){events.push(['descriptor',k]);return Object.getOwnPropertyDescriptor(t,k)},get(t,k){events.push(['get',k]);return t[k]}});return f({},source)});
check('proxy-false',()=>f(new Proxy({},{set(t,k,v){events.push(['set',k,v]);return false}}),{a:1}));
check('proto',()=>{const source=JSON.parse('{"__proto__":{"inherited":42}}');const target=f({},source);return [target.inherited,Object.hasOwn(target,'__proto__')]});
check('construct',()=>{const source={x:1},target={};return new f(target,source)===target});
process.emitWarning=original;console.log(JSON.stringify(out));

"#,
    );
}

#[test]
fn util_parse_args_preserves_defaults_getter_order_tokens_and_strict_writes() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-util-parse-args-contract.js"
    ));
}

#[test]
fn util_parse_args_uses_captured_intrinsics_after_nonconfigurable_guest_replacement() {
    compare_node_stream_source(
        r#"
const savedStringify=JSON.stringify;
for(const [owner,key] of [[Array.prototype,'slice'],[Array.prototype,'shift'],[Array.prototype,'unshift'],[Array.prototype,'push'],[Array.prototype,'map'],[Object,'hasOwn'],[Object,'entries'],[Reflect,'apply'],[String.prototype,'charAt'],[String.prototype,'startsWith'],[String.prototype,'includes'],[String.prototype,'indexOf'],[String.prototype,'slice']]){
Object.defineProperty(owner,key,{value(){throw Error('guest intrinsic '+key)},configurable:false,writable:false});
}
const parse=require('node:util').parseArgs;
const result=parse({args:['-abx','--no-flag','--','pos'],options:{alpha:{type:'boolean',short:'a'},beta:{type:'string',short:'b'},flag:{type:'boolean'}},allowNegative:true,allowPositionals:true,tokens:true});
process.stdout.write(savedStringify({name:parse.name,length:parse.length,prototype:Object.hasOwnProperty.call(parse,'prototype'),result})+'\n');
"#,
    );
}

#[test]
fn worker_message_port_transfer_validation_and_inspection_match_node() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),util=require('node:util');
const {MessageChannel}=require('node:worker_threads');
const {port1,port2}=new MessageChannel();
assert.throws(()=>port1.postMessage(null,[port1]),e=>e.name==='DataCloneError'&&e.code===25&&e.message==='Transfer list contains source port');
assert.match(util.inspect(port1),/active: true/);
const {port1:closed,port2:sender}=new MessageChannel();
closed.close();
assert.throws(()=>sender.postMessage(null,[closed]),e=>e.name==='DataCloneError'&&e.code===25&&e.message==='MessagePort in transfer list is already detached');
const {port1:duplicateSender}=new MessageChannel();
const duplicatePort=new MessageChannel().port1;
assert.throws(()=>duplicateSender.postMessage(null,[duplicatePort,duplicatePort]),e=>e.name==='DataCloneError'&&e.code===25&&e.message==='Transfer list contains duplicate MessagePort');
const {port1:optionSender}=new MessageChannel();
optionSender.postMessage({ok:true},{transfer:[]});
assert.throws(()=>optionSender.postMessage(null,{transfer:null}),e=>e.code==='ERR_INVALID_ARG_TYPE'&&e.message==='Optional options.transfer argument must be an iterable');
const buffer=new ArrayBuffer(8);
optionSender.postMessage({buffer},{transfer:[buffer]});
assert.strictEqual(buffer.byteLength,0);
console.log('worker MessagePort transfer: ok');
"#,
    );
}

#[test]
fn canonical_assertions_validate_rejections_and_share_success_results() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-canonical-assertions.js"
    ));
}

#[cfg(unix)]
#[test]
fn os_memory_functions_report_native_values_names_and_primitive_conversion() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),OriginalSymbol=globalThis.Symbol;globalThis.Symbol=function(){throw Error('public Symbol')};let os;
try{os=require('node:os')}finally{globalThis.Symbol=OriginalSymbol}
const out=[],physical=os.totalmem();
for(const name of ['freemem','totalmem']){
 const f=os[name],d=Object.getOwnPropertyDescriptor(f,Symbol.toPrimitive),hook=f[Symbol.toPrimitive];
 const value=f();assert(Number.isFinite(value)&&value>=0&&value<=physical);
 out.push([name,f.name,f.length,Object.getOwnPropertyNames(f),Reflect.ownKeys(f).map(String),d.writable,d.enumerable,d.configurable,hook.name,hook.length,hook===f]);
 assert.strictEqual(Function.prototype.toString.call(f),'function () { [native code] }');
 assert.strictEqual(f.valueOf(),f);assert.throws(()=>Reflect.construct(f,[]),TypeError);
 assert.strictEqual(typeof +f,'number');assert(/^\d+$/.test(String(f)));
 const original=os[name];os[name]=()=>-1;
 try{const number=original[Symbol.toPrimitive].call({unrelated:true},Symbol('hint'));assert(number>=0&&number<=physical);out.push('captured native value')}finally{os[name]=original}
}
console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(unix)]
#[test]
fn os_canonical_exports_reflection_constants_and_stable_host_values_match_node() {
    compare_node_stream_source(
        r#"
const os=require('node:os'),out=[];
for(const key of Reflect.ownKeys(os)){
 const d=Object.getOwnPropertyDescriptor(os,key),v=os[key];
 out.push([String(key),d.writable,d.enumerable,d.configurable,typeof v]);
 if(typeof v==='function'){
  let constructible=true;try{Reflect.construct(Object,[],v)}catch{constructible=false}
  out.push([v.name,v.length,constructible,Reflect.ownKeys(v).map(String),Object.getOwnPropertyNames(v).map(k=>{const d=Object.getOwnPropertyDescriptor(v,k);return[k,d.writable,d.enumerable,d.configurable]}),Function.prototype.toString.call(v)]);
  if(v[Symbol.toPrimitive])out.push([v[Symbol.toPrimitive].name,v[Symbol.toPrimitive].length,Function.prototype.toString.call(v[Symbol.toPrimitive])]);
 }
}
out.push(os.constants, Object.getPrototypeOf(os.constants)===null);
for(const k of ['dlopen','errno','signals','priority'])out.push([k,Object.getPrototypeOf(os.constants[k])===null,Object.isFrozen(os.constants[k])]);
out.push(os.networkInterfaces(),os.userInfo(),os.homedir(),os.hostname(),os.machine(),os.version(),os.release(),os.type(),os.arch(),os.platform(),os.endianness(),os.availableParallelism());
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn canonical_inspection_preserves_inherited_getter_receivers_cycles_and_depth() {
    compare_node_stream_source(
        r#"
const inspect=require('node:util').inspect,out=[];
class X { constructor(){this._y=123}get y(){return this._y} }
out.push(inspect(new X(),{getters:true,showHidden:true}));
class A { constructor(B){this.B=B}get b(){return this.B} }
class B { constructor(){this.A=new A(this)}get a(){return this.A} }
out.push(inspect(new B(),{depth:1,getters:true,showHidden:true}));
const value={get x(){throw 'getter failed'},get y(){return {nested:true}},set z(value){}};
for(const getters of [false,true,'get','set'])out.push(inspect(value,{getters,sorted:true,compact:false}));
const d=Object.getOwnPropertyDescriptor(inspect,'defaultOptions');out.push([d.enumerable,d.configurable,d.get.name,d.set.name]);
for(const options of [null,1,'x',Symbol('x'),()=>{}])try{inspect.defaultOptions=options;out.push('ok')}catch(e){out.push([e.name,e.code,e.message])}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn canonical_inspection_unwraps_proxies_without_traps_and_keeps_binding_identity() {
    compare_node_source_with_args(
        r#"
const inspect=require('node:util').inspect,{getProxyDetails}=require('internal/test/binding').internalBinding('util'),out=[];
let calls=0;const target={x:1},handler={get(){calls++;throw Error('get trap')},ownKeys(){calls++;throw Error('keys trap')},getPrototypeOf(){calls++;throw Error('prototype trap')}};
const proxy=new Proxy(target,handler);
for(const flag of [undefined,true,false,1,'true',null]){
 const value=getProxyDetails(proxy,flag);out.push(flag===true?[value[0]===target,value[1]===handler]:value===target);
}
const details=getProxyDetails(proxy);out.push([details[0]===target,details[1]===handler]);
out.push(inspect(proxy),inspect(proxy,{showProxy:true}),calls);
const revoked=Proxy.revocable({},{});revoked.revoke();out.push(getProxyDetails(revoked.proxy),getProxyDetails(revoked.proxy,false),inspect(revoked.proxy),getProxyDetails({})===undefined);
const original=require('internal/util/inspect');out.push(original.inspect===inspect,original.format===require('node:util').format,original.formatWithOptions===require('node:util').formatWithOptions);
for(const v of [undefined,null,{},[],new Uint8Array(1),new Proxy({},{}),Symbol('External')])out.push(require('util').types.isExternal(v));
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn native_inspection_class_fallback_uses_slots_and_data_tags_without_public_getters() {
    compare_node_source_with_args(
        r#"
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),out=[];let calls=0;
const plain=Object.create(null),tagged=Object.create(null),accessor=Object.create(null),ownConstructor={};
Object.defineProperty(tagged,Symbol.toStringTag,{value:'Tagged'});Object.defineProperty(accessor,Symbol.toStringTag,{get(){calls++;throw Error('tag getter')}});
Object.defineProperty(ownConstructor,'constructor',{get(){calls++;throw Error('constructor getter')}});
const array=[],map=new Map(),typed=new Uint16Array(1);for(const v of [array,map,typed])Object.setPrototypeOf(v,null);
const original=globalThis.Symbol;globalThis.Symbol=function(){throw Error('public Symbol')};
try{for(const v of [plain,tagged,accessor,ownConstructor,array,map,typed])out.push(getConstructorName(v))}finally{globalThis.Symbol=original}
out.push(calls);console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn native_proxy_details_preserve_slot_identity_revocation_and_trap_isolation() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-proxy-details.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_collection_previews_keep_iterator_positions_live_slots_and_return_conventions() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-collection-preview.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn canonical_util_types_preserve_native_sources_javascript_sources_export_order_and_identity() {
    compare_node_source_with_args(
        r#"
const types=require('util/types'),internal=require('internal/util/types'),raw=require('internal/test/binding').internalBinding('types');
const out=[types===internal,types===require('util').types,Object.keys(raw),Object.entries(types).map(([key,value])=>[key,value.name,value.length,Function.prototype.toString.call(value),Object.hasOwn(value,'prototype'),Object.getOwnPropertyDescriptor(types,key)])];
out.push(Object.keys(raw).every(key=>raw[key]===types[key]),types.isArrayBufferView===ArrayBuffer.isView);
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn boxed_primitive_brands_use_internal_values_and_reject_forged_properties_and_proxies() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-boxed-primitive-slots.js"),
        &[],
    );
}
