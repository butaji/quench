//! Embedding API regressions: dates.

use super::*;

const PRIVATE_UPDATES_SOURCE: &str = r#"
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
"#;

const PRIVATE_UPDATES_OUTPUT: &[&str] = &[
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
];

#[test]
fn regression_private_updates_share_numeric_and_reference_semantics() {
    assert_output_in_execution_modes(PRIVATE_UPDATES_SOURCE, PRIVATE_UPDATES_OUTPUT);
}

const SUPER_CALL_UPDATES_SOURCE: &str = r#"var events=[];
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
"#;

const SUPER_CALL_UPDATES_OUTPUT: &[&str] = &[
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
];

#[test]
fn regression_super_calls_and_updates_share_receiver_references() {
    assert_output_in_execution_modes(SUPER_CALL_UPDATES_SOURCE, SUPER_CALL_UPDATES_OUTPUT);
}

const TYPED_SET_OFFSET_SOURCE: &str = r#"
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
"#;

const TYPED_SET_OFFSET_OUTPUT: &[&str] = &[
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
];

#[test]
fn regression_typed_set_validates_after_offset_and_roots_sources() {
    assert_output_in_execution_modes(TYPED_SET_OFFSET_SOURCE, TYPED_SET_OFFSET_OUTPUT);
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
