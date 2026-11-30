//! Embedding API regressions: dates.

use super::*;

#[test]
fn regression_private_updates_share_numeric_and_reference_semantics() {
    assert_output_in_execution_modes(
        r#"
            var receiverReads = 0;
            class Counter {
                #value = '4';
                #big = 3n;
                #method() {}
                static #static = 10;
                read() { return this.#value; }
                post(object = this) { return object.#value++; }
                pre() { return ++this.#value; }
                down() { return this.#value--; }
                big() { print(this.#big++ === 3n); print(--this.#big === 3n); }
                method() { return this.#method++; }
                static down() { return --this.#static; }
                static take(value) {
                    return (() => { receiverReads++; return value; })().#value++;
                }
            }
            var counter = new Counter();
            print(counter.post()); print(counter.read());
            print(counter.pre()); print(counter.down()); print(counter.read());
            counter.big();
            try { counter.method(); } catch (error) { print(error.name); }
            try { counter.post(new Proxy(counter, {})); } catch (error) { print(error.name); }
            Object.freeze(counter);
            print(counter.post()); print(counter.read());
            print(Counter.down());
            print(Counter.take(counter)); print(receiverReads); print(counter.read());
            var events = [], stored = 9n;
            class Accessor {
                get #value() {
                    events.push('get');
                    return {[Symbol.toPrimitive]() { events.push('convert'); $262.gc(); return stored; }};
                }
                set #value(value) { events.push('set'); $262.gc(); stored = value; }
                post() { return this.#value++; }
                pre() { return ++this.#value; }
            }
            var accessor = Object.freeze(new Accessor());
            print(accessor.post() === 9n); print(stored === 10n);
            print(accessor.pre() === 11n); print(stored === 11n);
            print(events.join(','));
            "#,
        &[
            "4",
            "5",
            "6",
            "6",
            "5",
            "true",
            "true",
            "TypeError",
            "TypeError",
            "5",
            "6",
            "9",
            "6",
            "1",
            "7",
            "true",
            "true",
            "true",
            "true",
            "get,convert,set,get,convert,set",
        ],
    );
}

#[test]
fn regression_numeric_date_parsing_preserves_iso_and_legacy_boundaries() {
    let source = r#"var cases=[["1997-03-08 1:1:1.01", [1997, 2, 8, 1, 1, 1, 10]], ["1997-03-08 11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["1997-3-08 11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["1997-3-8 11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["+001997-3-8 11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["+001997-03-8 11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["1997-03-08 11:19", [1997, 2, 8, 11, 19, 0, 0]], ["1997-03-08 1:19", [1997, 2, 8, 1, 19, 0, 0]], ["1997-03-08 1:1", [1997, 2, 8, 1, 1, 0, 0]], ["1997-03-08 1:1:01", [1997, 2, 8, 1, 1, 1, 0]], ["1997-03-08 1:1:1", [1997, 2, 8, 1, 1, 1, 0]], ["1997-03-08 11", "NaN"], ["1997-03-08 11:19:10-07", 857845150000], ["1997-03-08 11:19:10-0700", 857845150000], ["1997-03-08T11:19:10-07", "NaN"], ["1997-03-08T", "NaN"], ["1997-3-8T11:19:20", "NaN"], ["1997-03-8T11:19:20", "NaN"], ["+001997-3-8T11:19:20", "NaN"], ["1997-03-08T1:19", "NaN"], ["1997-03-08T1:1", "NaN"], ["1997-03-08T1:1:01", "NaN"], ["1997-03-08T1:1:1", "NaN"], ["1997-03-08T11:19:10-0700", 857845150000], ["1997-03-08 11:19:10-7", 857845150000], ["1997-03-08 11:19:10-7:0", 857845150000], ["1997-03-08 11:19:10-0799", 857851090000], ["1997-03-08 11:19:10-007", 857820370000], ["1997-03-08T11:19:10+24:00", "NaN"], ["1997-03-08T24:00:00.001", "NaN"], ["1997-03-08 24:00", [1997, 2, 9, 0, 0, 0, 0]], ["1997-03-08 24:00:00.0001", [1997, 2, 9, 0, 0, 0, 0]], ["1997-03-08T24:00:00.0001", "NaN"], ["1997-03-08 1:1:1.", "NaN"], ["1997-03-08T01:01:01.", "NaN"], ["1997-03-08T01:01:01.0001", [1997, 2, 8, 1, 1, 1, 0]], ["1997-13-08", "NaN"], ["1997-02-30", 857260800000], ["1997-03-08t11:19:20z", 857819960000], ["1997-03-08T11:19:20Z", 857819960000], ["1997-3-8", [1997, 2, 8, 0, 0, 0, 0]], ["1997-03-08", 857779200000], ["1997-00-08T11:00", "NaN"], ["1997-03-32T11:00", "NaN"], ["1997-03-08T11:60", "NaN"], ["1997-03-08T11:19:60", "NaN"], ["1997-03-08T11:19:00+00:60", "NaN"], ["1997-03-08T11:19:00+1\u00e92", "NaN"], ["1997-03-08T11:19:00.1x", "NaN"], ["1997-03-08T11:19:00+04:30", 857803740000], ["1997-03-08T11:19:00-04:30", 857836140000], ["+001997-03-08T11:19:20", [1997, 2, 8, 11, 19, 20, 0]], ["-000000-03-08T11:19:20", "NaN"]];
for(var pair of cases){var expected=Array.isArray(pair[1])?new Date(...pair[1]).getTime():pair[1]==="NaN"?NaN:pair[1];print(Object.is(Date.parse(pair[0]),expected));print(Object.is(new Date(pair[0]).getTime(),expected));}
var calls=0,hint,source={ [Symbol.toPrimitive](h){calls++;hint=h;$262.gc();return "1997-03-08 1:1:1.01";}};print(Date.parse(source)===Date.parse(cases[0][0]) && calls===1 && hint==="string");print(new Date(source).getTime()===Date.parse(cases[0][0]) && calls===2 && hint==="default");
var reason={};try{Date.parse({toString(){throw reason;}});print(false);}catch(e){print(e===reason);}
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "date-parse.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-date-parse-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            Runtime::new(host).execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 109]);
        }
    }
}

#[test]
fn regression_date_primitive_conversion_uses_method_hint_and_ordinary_fallback() {
    let source = r#"var hook=Date.prototype[Symbol.toPrimitive], d=new Date(123), seen=[];
Object.defineProperty(d,Symbol.toPrimitive,{configurable:true,value:function(h){seen.push(h);$262.gc();return h==='default'?7:h==='number'?11:'text';}});
print(0+d===7);print(d==7);print(Number(d)===11);print(String(d)==='text');print(seen.join('|')==='default|default|number|string');
delete d[Symbol.toPrimitive];print(0+d==='0'+d.toString());print(Number(d)===123);
for(var absent of [undefined,null]){
 Object.defineProperty(d,Symbol.toPrimitive,{configurable:true,value:absent});
 var log=[];d.valueOf=function(){log.push('valueOf');$262.gc();return 17;};d.toString=function(){log.push('toString');$262.gc();return 'text';};
 print(0+d===17 && log.join('|')==='valueOf');log=[];print(String(d)==='text' && log.join('|')==='toString');
 d.valueOf=function(){log.push('valueOf');$262.gc();return {};};log=[];print(0+d==='0text' && log.join('|')==='valueOf|toString');
}
delete d[Symbol.toPrimitive];delete d.valueOf;delete d.toString;delete Date.prototype[Symbol.toPrimitive];
print(0+d===123);print(d==123);print(String(d)===d.toString());print(0+new Date(NaN)!==0+new Date(NaN));
var log=[], object={valueOf(){log.push('valueOf');$262.gc();return 19;},toString(){log.push('toString');$262.gc();return 'text';}};
print(hook.call(object,'default')==='text' && log.join('|')==='toString');log=[];print(hook.call(object,'number')===19 && log.join('|')==='valueOf');
object[Symbol.toPrimitive]=function(){throw 'must not be used';};log=[];print(hook.call(object,'string')==='text' && log.join('|')==='toString');
for(var hint of [undefined,null,1,{},'invalid']){try{hook.call(object,hint);print(false);}catch(e){print(e instanceof TypeError);}}
for(var receiver of [undefined,null,1,'text',true]){try{hook.call(receiver,'default');print(false);}catch(e){print(e instanceof TypeError);}}
var log=[], proxy=new Proxy(Object.create(null),{get(t,k,r){log.push(k);$262.gc();return undefined;}});
try{0+proxy;print(false);}catch(e){print(e instanceof TypeError && log.length===3 && log[0]===Symbol.toPrimitive && log[1]==='valueOf' && log[2]==='toString');}
var log=[], reason={}, date=new Date(0);Object.defineProperty(date,Symbol.toPrimitive,{get(){log.push('hook');$262.gc();throw reason;}});
try{0+date;print(false);}catch(e){print(e===reason && log.join('|')==='hook');}
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "date-primitive.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-date-primitive-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 32]);
        }
    }
}

#[test]
fn regression_destructuring_iterator_steps_validate_results_and_mark_abrupt_completion() {
    let source = r#"var cases=[['array-spread',v=>[...v]],['call-spread',v=>(()=>{})(...v)],['for-of',v=>{for(var x of v){}}],['destructure',v=>{var [a]=v;}],['rest',v=>{var [...a]=v;}],['array-from',v=>Array.from(v)],['map',v=>new Map(v)],['set',v=>new Set(v)],['weak-map',v=>new WeakMap(v)],['weak-set',v=>new WeakSet(v)],['typed-array',v=>new Int8Array(v)],['typed-from',v=>Int8Array.from(v)],['yield-star',v=>{var g=(function*(){yield* v;})();g.next();}]];
for(var entry of cases){var iterable={[Symbol.iterator](){return {next(){return 1;}};}};try {entry[1](iterable);print(entry[0]+':no-error');}catch(e){print(entry[0]+':'+(e instanceof TypeError));}}
var patterns=[
 value=>{var [x]=value;},value=>{let [x]=value;},value=>{const [x]=value;},
 value=>{var x;[x]=value;},value=>(function([x]){})(value),value=>{try{throw value;}catch([x]){}},
 value=>{for(var [x] of [value]){}},value=>(([x])=>{})(value),value=>(function*([x]){})(value)
];
for(var bad of [null,undefined,1,true,'a',Symbol.iterator]){
 for(var apply of patterns.slice(0,9)){var closed=0;var iterable={[Symbol.iterator](){return {next(){return bad;},return(){closed++;return {};}};}};try {apply(iterable);print(false);}catch(e){print(e instanceof TypeError && closed===0);}}
}
var variants=[value=>{var [x]=value;},value=>{var [...x]=value;},value=>{var x;[x]=value;},value=>{var x;[...x]=value;}];
for(var apply of variants){for(var phase of ['next','done','value']){var closed=0, reason={};var iterable={[Symbol.iterator](){return {next(){if(phase==='next')throw reason;return {get done(){if(phase==='done')throw reason;return false;},get value(){if(phase==='value')throw reason;$262.gc();return 1;}};},return(){closed++;throw 'close';}};}};try{apply(iterable);print(false);}catch(e){print(e===reason && closed===0);}}}
var closed=0, reason={}, iterator={[Symbol.iterator](){return this;},next(){return {done:false,value:undefined};},return(){closed++;return {};}};
try {var [x=(()=>{throw reason;})()]=iterator;}catch(e){print(e===reason && closed===1);}
var log=[], count=0, iterable={[Symbol.iterator](){return this;},get next(){log.push('next');return function(){count++;return {done:count>2,value:count};};},return(){log.push('return');return {};}};
var [a,b]=iterable; print(a===1 && b===2 && log.join('|')==='next|return');
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "destructuring-completion.js").unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-destructuring-completion-{}",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(
                output.lines().as_slice(),
                &[
                    "array-spread:true",
                    "call-spread:true",
                    "for-of:true",
                    "destructure:true",
                    "rest:true",
                    "array-from:true",
                    "map:true",
                    "set:true",
                    "weak-map:true",
                    "weak-set:true",
                    "typed-array:true",
                    "typed-from:true",
                    "yield-star:true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true"
                ]
            );
        }
    }
}

#[test]
fn regression_computed_method_updates_preserve_syntax_and_annex_b_targets() {
    assert_output_in_execution_modes(
        r#"var i=0;var first={["m"+ ++i](){return 1;}};print(first.m1());print(i);
var j=0;var second={["m"+j++](){return 2;}};print(second.m0());print(j);
var k=0;var third={[++k](){return 3;}};print(third[1]());
var n=0;class C{["m"+ ++n](){return 4;}}print(new C().m1());
var g=0;var getter={get ["m"+ ++g](){return 5;}};print(getter.m1);
var p=0;var setter={set ["m"+ ++p](value){this.saved=value;}};setter.m1=6;print(setter.saved);
var c=0;var closure={[++c](value=7){return ()=>value;}};print(closure[1]()());
print(first.m1.toString());
var calls=0;function target(){calls++;return 7;}
for(var code of ['target()=3','target()+=3','++target()','target()++']){
 try{eval(code);print('accepted');}catch(e){print(e instanceof ReferenceError);}
 print(calls);
}
for(var code of ['target() ||= 3','target?.()=3']){
 try{Function(code);print('accepted');}catch(e){print(e instanceof SyntaxError);}
}
"#,
        &[
            "1",
            "1",
            "2",
            "1",
            "3",
            "4",
            "5",
            "6",
            "7",
            "[\"m\"+ ++i](){return 1;}",
            "true",
            "1",
            "true",
            "2",
            "true",
            "3",
            "true",
            "4",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_global_property_updates_preserve_binding_identity() {
    assert_output_in_execution_modes(
        r#"var visible=3;var alias=globalThis;alias.visible++;print(visible);globalThis.visible--;print(visible);
    let shadow=7;Object.defineProperty(globalThis,'shadow',{value:2,writable:true,configurable:true});print(globalThis.shadow++);print(shadow);print(globalThis.shadow);
    globalThis.shadow=6;print(shadow);print(globalThis.shadow);
    const fixed=9;Object.defineProperty(globalThis,'fixed',{value:4,writable:true,configurable:true});print(globalThis.fixed++);print(fixed);print(globalThis.fixed);
    function local(){let globalThis={field:1};let field=8;print(globalThis.field++);print(globalThis.field);print(field);}local();
    "#,
        &[
            "4", "3", "2", "7", "3", "7", "6", "4", "9", "5", "1", "2", "8",
        ],
    );
}

#[test]
fn regression_super_calls_and_updates_share_receiver_references() {
    assert_output_in_execution_modes(
        r#"var events=[];
    class Base {
     get value(){events.push('get:'+this.tag);return this.count;}
     set value(v){events.push('set:'+this.tag);this.count=v;}
     get method(){events.push('method:'+this.tag);return function(v){events.push('call:'+this.tag);return this.count+v;};}
    }
    class Derived extends Base {
     constructor(){super();this.tag='D';this.count=3;}
     test(){
      print(super.value);print(super.method(4));print(super['method'](5));
      print(super.value++);print(++super['value']);print(this.count);
      print(events.join('|'));
     }
    }
    new Derived().test();
    var key=Symbol('key');
    class SymbolBase {get [key](){return this.count;}set [key](v){this.count=v;}}
    class SymbolDerived extends SymbolBase {constructor(){super();this.count=8n;}test(){print(super[key]++ === 8n);print(++super[key] === 10n);print(this.count === 10n);}}
    new SymbolDerived().test();
    class StaticBase {static get value(){return this.count;}}
    class StaticDerived extends StaticBase {static count=12;static test(){print(super.value);}}
    StaticDerived.test();
    var home={get value(){return this.count;},set value(v){this.count=v;}};
    var object={count:20,__proto__:home,test(){print(super.value++);print(this.count);}};object.test();
    "#,
        &[
            "3",
            "7",
            "8",
            "3",
            "5",
            "5",
            "get:D|method:D|call:D|method:D|call:D|get:D|set:D|get:D|set:D",
            "true",
            "true",
            "true",
            "12",
            "20",
            "21",
        ],
    );
}

#[test]
fn regression_typed_set_validates_after_offset_and_roots_sources() {
    assert_output_in_execution_modes(
        r#"
var target = new Int32Array(1); $262.detachArrayBuffer(target.buffer);
try { target.set(null, {valueOf(){throw 'offset';}}); } catch(e){print(e);}
try { target.set([], -1); } catch(e){print(e instanceof RangeError);}
try { target.set([], Infinity); } catch(e){print(e instanceof TypeError);}
var target = new Int32Array(1), order=[];
try { target.set({get length(){order.push('length');throw 'source';}}, Infinity); } catch(e){print(e);}
print(order.join(','));
var source = new Int32Array(0); $262.detachArrayBuffer(source.buffer);
try { new Int32Array(1).set(source, Infinity); } catch(e){print(e instanceof TypeError);}
var target = new Int32Array(2), order=[];
target.set({get length(){$262.detachArrayBuffer(target.buffer);return 2;}, get 0(){order.push('get0');return {valueOf(){order.push('convert0');return 1;}};}, get 1(){order.push('get1');return {valueOf(){order.push('convert1');return 2;}};}});
print(order.join(','));
var target = new Int32Array(1);
try {target.set(null, {valueOf(){$262.gc();return 0;}});} catch(e){print(e instanceof TypeError);}
var target = new Uint8Array(3);
target.set(Object.create({get length(){$262.gc();return 2;}, get 0(){$262.gc();return 7;}, get 1(){$262.gc();return 8;}}), {valueOf(){$262.gc();return 1;}});
print(target.join(','));
try {Uint8Array.prototype.set.call({}, [], {valueOf(){throw 'offset';}});} catch(e){print(e instanceof TypeError);}
var source = new Int32Array(1), target=new Int32Array(1);
try {target.set(source, {valueOf(){$262.detachArrayBuffer(source.buffer);return -1;}});} catch(e){print(e instanceof RangeError);}
var target = new Int32Array(1);
try {target.set({get length(){throw 'length';}}, {valueOf(){$262.detachArrayBuffer(target.buffer);return 0;}});} catch(e){print(e instanceof TypeError);}
var target = new Uint8Array(new ArrayBuffer(2).transferToImmutable()), order=[];
try {target.set({get length(){order.push('length');return 0;}}, {valueOf(){order.push('offset');return 0;}});} catch(e){print(e instanceof TypeError);}
print(order.length);
"#,
        &[
            "offset",
            "true",
            "true",
            "source",
            "length",
            "true",
            "get0,convert0,get1,convert1",
            "true",
            "0,7,8",
            "true",
            "true",
            "true",
            "true",
            "0",
        ],
    );
}

#[test]
fn script_requests_use_the_validated_runtime_boundary() {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime
        .compile_and_execute(ExecutionRequest::script("print(40 + 2);", "boundary.js"))
        .unwrap();
    assert_eq!(view.lines().as_slice(), ["42"]);
}
