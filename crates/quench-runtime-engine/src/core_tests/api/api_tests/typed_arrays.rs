//! Embedding API regressions: typed arrays.

use super::*;

const TYPED_FILL_VALUE_SURVIVES_COLLECTING_BOUNDS_SOURCE: &str = r#"
            for (var Constructor of [BigInt64Array, BigUint64Array]) {
                for (var bound of ['start', 'end']) {
                    var log = [];
                    var source = new Constructor([1n, 2n, 3n]);
                    var value = {valueOf() {log.push('value'); return 7n;}};
                    var index = {valueOf() {log.push(bound); $262.gc(); return bound === 'start' ? 1 : 2;}};
                    var result = bound === 'start' ? source.fill(value, index) : source.fill(value, 0, index);
                    print(source.join(','));
                    print(result === source);
                    print(log.join(','));
                }
            }
            for (var phase of ['value', 'start', 'end']) {
                var source = new BigInt64Array(3);
                var log = [];
                function step(name, result) {
                    return {valueOf() {
                        log.push(name);
                        if (phase === name) { $262.detachArrayBuffer(source.buffer); $262.gc(); }
                        return result;
                    }};
                }
                try { source.fill(step('value', 7n), step('start', 0), step('end', 2)); }
                catch (error) {print(error instanceof TypeError);}
                print(log.join(','));
            }
            "#;

const TYPED_FILL_VALUE_SURVIVES_COLLECTING_BOUNDS_EXPECTED: &[&str] = &[
    "1,7,7",
    "true",
    "value,start",
    "7,7,3",
    "true",
    "value,end",
    "1,7,7",
    "true",
    "value,start",
    "7,7,3",
    "true",
    "value,end",
    "true",
    "value,start,end",
    "true",
    "value,start,end",
    "true",
    "value,start,end",
];

#[test]
fn regression_typed_fill_value_survives_collecting_bounds() {
    assert_output_in_execution_modes(
        TYPED_FILL_VALUE_SURVIVES_COLLECTING_BOUNDS_SOURCE,
        TYPED_FILL_VALUE_SURVIVES_COLLECTING_BOUNDS_EXPECTED,
    );
}

const TYPED_SOURCE_COPIES_PRESERVE_BITS_AND_CONTENT_TYPE_SOURCE: &str = r#"
var g=$262.createRealm().global;
for (var C of [Float32Array,g.Float32Array]) {
 var bits=new Uint32Array([0x7f800001,0x7fffffff,0xff800001,0xffffffff]);
 var src=new Float32Array(bits.buffer);var dst=new C(src);
 print(new Uint32Array(dst.buffer).join(','));print(dst.buffer !== src.buffer);
 var out=new C(4);out.set(src);print(new Uint32Array(out.buffer).join(','));
}
var bits=new Uint32Array([1,0x7ff00000,0xffffffff,0xfff7ffff]);var src=new Float64Array(bits.buffer);
print(new Uint32Array(new Float64Array(src).buffer).join(','));
var dst=new Float64Array(2);dst.set(src);print(new Uint32Array(dst.buffer).join(','));
var words=new Uint16Array([0x7c01,0x7fff,0xfc01,0xffff]);var src=new Float16Array(words.buffer);
print(new Uint16Array(new Float16Array(src).buffer).join(','));
var dst=new Float16Array(4);dst.set(src);print(new Uint16Array(dst.buffer).join(','));
var bits=new Uint32Array([0x7f800001,0x7fffffff,0xff800001,0xffffffff]);
var view=new Float32Array(bits.buffer);view.set(view.subarray(0,3),1);print(bits.join(','));
var src=new Uint8Array([1,2,3,4]);src.set(src.subarray(1));print(src.join(','));
var buf=new ArrayBuffer(16);new Uint8Array(buf).set([1,2,3,4]);var src=new Uint8Array(buf,0,4);
var dst=new Uint16Array(buf,0,4);dst.set(src);print(dst.join(','));
var src=new Uint16Array([17,18,19,20]);var dst=new Uint8Array(src.buffer,3,4);dst.set(src);print(dst.join(','));
var src=new BigInt64Array([-1n,2n]);print(new BigUint64Array(src).join(','));
var dst=new BigUint64Array(2);dst.set(src);print(dst.join(','));
for(var length of [0,1]){
 try{new Uint8Array(new BigInt64Array(length));}catch(e){print(e instanceof TypeError);}
 try{new BigInt64Array(new Uint8Array(length));}catch(e){print(e instanceof TypeError);}
 try{new Uint8Array(length).set(new BigInt64Array(length));}catch(e){print(e instanceof TypeError);}
 try{new BigInt64Array(length).set(new Uint8Array(length));}catch(e){print(e instanceof TypeError);}
}
try{new Uint8Array(0).set(new BigInt64Array(1));}catch(e){print(e instanceof RangeError);}
var shared=new SharedArrayBuffer(16);new Uint32Array(shared).set([0x7f800001,0x7fffffff,0xff800001,0xffffffff]);
var src=new Float32Array(shared);print(new Uint32Array(new Float32Array(src).buffer).join(','));
var dst=new Float32Array(4);dst.set(src);print(new Uint32Array(dst.buffer).join(','));
var src=new Float32Array(new Uint32Array([0x7f800001,0x7fffffff]).buffer), dst=new Float32Array(2);
dst.set(src,{valueOf(){$262.gc();new Uint32Array(src.buffer)[0]=0xff800001;return 0;}});print(new Uint32Array(dst.buffer).join(','));
"#;

const TYPED_SOURCE_COPIES_PRESERVE_BITS_AND_CONTENT_TYPE_EXPECTED: &[&str] = &[
    "2139095041,2147483647,4286578689,4294967295",
    "true",
    "2139095041,2147483647,4286578689,4294967295",
    "2139095041,2147483647,4286578689,4294967295",
    "true",
    "2139095041,2147483647,4286578689,4294967295",
    "1,2146435072,4294967295,4294443007",
    "1,2146435072,4294967295,4294443007",
    "31745,32767,64513,65535",
    "31745,32767,64513,65535",
    "2139095041,2139095041,2147483647,4286578689",
    "2,3,4,4",
    "1,2,3,4",
    "17,18,19,20",
    "18446744073709551615,2",
    "18446744073709551615,2",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "2139095041,2147483647,4286578689,4294967295",
    "2139095041,2147483647,4286578689,4294967295",
    "4286578689,2147483647",
];

#[test]
fn regression_typed_source_copies_preserve_bits_and_content_type() {
    assert_output_in_execution_modes(
        TYPED_SOURCE_COPIES_PRESERVE_BITS_AND_CONTENT_TYPE_SOURCE,
        TYPED_SOURCE_COPIES_PRESERVE_BITS_AND_CONTENT_TYPE_EXPECTED,
    );
    assert_output_in_execution_modes(
        r#"
var src=new Float32Array(new Uint32Array([0x7f800001,0x7fffffff]).buffer.transferToImmutable());
print(new Uint32Array(new Float32Array(src).buffer).join(','));
var dst=new Float32Array(2);dst.set(src);print(new Uint32Array(dst.buffer).join(','));
"#,
        &["2139095041,2147483647", "2139095041,2147483647"],
    );
}

const TYPED_INTEGRITY_USES_INDEXED_AND_NAMED_DESCRIPTORS_SOURCE: &str = r#"
for(var op of ['seal','freeze']) for(var length of [0,1]) {
 var t=new Int32Array(length), symbol=Symbol();t.extra=1;t[symbol]=2;
 var result='ok';try{Object[op](t);}catch(e){result=e.name;}
 var d=Object.getOwnPropertyDescriptor(t,'extra'), s=Object.getOwnPropertyDescriptor(t,symbol);
 print([op,length,result,Object.isExtensible(t),Object.isSealed(t),Object.isFrozen(t),d.configurable,d.writable,s.configurable].join(','));
 if(length) print(Object.getOwnPropertyDescriptor(t,'0').configurable);
}
for(var op of ['seal','freeze']){
 var t=new Int32Array(new ArrayBuffer(0,{maxByteLength:8}));
 try{Object[op](t);}catch(e){print(e instanceof TypeError);}
 print(Object.isExtensible(t));print(Reflect.preventExtensions(t));
}
var t=new Int32Array(1);t.extra=3;$262.detachArrayBuffer(t.buffer);Object.freeze(t);
print(Object.isFrozen(t));print(Object.isSealed(t));print(Object.getOwnPropertyDescriptor(t,'extra').writable);
var t=new Int32Array(0), symbol=Symbol(); t[symbol]=4;Object.seal(t);
print(Object.getOwnPropertyDescriptor(t,symbol).configurable);print(Object.isFrozen(t));
Object.freeze(t);print(Object.getOwnPropertyDescriptor(t,symbol).writable);print(Object.isFrozen(t));
"#;

const TYPED_INTEGRITY_USES_INDEXED_AND_NAMED_DESCRIPTORS_EXPECTED: &[&str] = &[
    "seal,0,ok,false,true,false,false,true,false",
    "seal,1,TypeError,false,false,false,true,true,true",
    "true",
    "freeze,0,ok,false,true,true,false,false,false",
    "freeze,1,TypeError,false,false,false,true,true,true",
    "true",
    "true",
    "true",
    "false",
    "true",
    "true",
    "false",
    "true",
    "true",
    "false",
    "false",
    "false",
    "false",
    "true",
];

#[test]
fn regression_typed_integrity_uses_indexed_and_named_descriptors() {
    assert_output_in_execution_modes(
        TYPED_INTEGRITY_USES_INDEXED_AND_NAMED_DESCRIPTORS_SOURCE,
        TYPED_INTEGRITY_USES_INDEXED_AND_NAMED_DESCRIPTORS_EXPECTED,
    );
}

const TYPED_CONSTRUCTOR_RESOLVES_PROTOTYPE_BEFORE_OBJECT_EFFECTS_SOURCE: &str = r#"
for (var C of [Uint8Array, Int32Array, Float32Array, BigInt64Array]) {
    var order=[];
    var Target=(function(){}).bind(null);
    Object.defineProperty(Target,'prototype',{get(){order.push('prototype'); $262.gc(); return {tag:C.name};}});
    var arraylike={get length(){order.push('length'); $262.gc(); return 0;}};
    var view=Reflect.construct(C,[arraylike],Target);
    print(order.join(',')); print(Object.getPrototypeOf(view).tag === C.name);
}
var order=[];
var Target=(function(){}).bind(null);
Object.defineProperty(Target,'prototype',{get(){order.push('prototype'); throw 'prototype error';}});
var offset={valueOf(){order.push('offset');throw 'offset error';}};
try {Reflect.construct(Int32Array,[new ArrayBuffer(8),offset],Target);} catch(e) {print(e);}
print(order.join(','));
order=[];
try {Reflect.construct(Int32Array,[-1],Target);} catch(e) {print(e instanceof RangeError);}
print(order.join(','));
var buffer=new ArrayBuffer(8);
$262.detachArrayBuffer(buffer);
var length={valueOf(){throw 'length error';}};
try {new Int32Array(buffer,1,length);} catch(e) {print(e instanceof RangeError);}
try {new Int32Array(buffer,0,length);} catch(e) {print(e);}
try {new Int32Array(buffer,0,0);} catch(e) {print(e instanceof TypeError);}
var order=[];
var buffer=new ArrayBuffer(8);
var Target=(function(){}).bind(null);
Object.defineProperty(Target,'prototype',{get(){order.push('prototype');$262.detachArrayBuffer(buffer);return {};}});
var offset={valueOf(){order.push('offset');return 1;}};
var length={valueOf(){order.push('length');return 0;}};
try {Reflect.construct(Int32Array,[buffer,offset,length],Target);} catch(e) {print(e instanceof RangeError);}
print(order.join(','));
var g=$262.createRealm().global;
print(g.$262.global === g);
var detached = new g.ArrayBuffer(8); g.$262.detachArrayBuffer(detached); print(detached.byteLength);
g.eval('var Target = function Target() {}; Target.prototype=null;');
var home = g.Int32Array.prototype;
g.Int32Array = function(){throw 'mutable intrinsic';};
var result=Reflect.construct(Int32Array,[2],g.Target);
print(Object.getPrototypeOf(result) === home);
print(Object.getPrototypeOf(result.buffer) === ArrayBuffer.prototype);
class Derived extends Uint16Array {}
var derived=new Derived([1,2]);print(derived instanceof Derived);print(derived.join(','));
"#;

const TYPED_CONSTRUCTOR_RESOLVES_PROTOTYPE_BEFORE_OBJECT_EFFECTS_EXPECTED: &[&str] = &[
    "prototype,length",
    "true",
    "prototype,length",
    "true",
    "prototype,length",
    "true",
    "prototype,length",
    "true",
    "prototype error",
    "prototype",
    "true",
    "",
    "true",
    "length error",
    "true",
    "true",
    "prototype,offset",
    "true",
    "0",
    "true",
    "true",
    "true",
    "1,2",
];

#[test]
fn regression_typed_constructor_resolves_prototype_before_object_effects() {
    assert_output_in_execution_modes(
        TYPED_CONSTRUCTOR_RESOLVES_PROTOTYPE_BEFORE_OBJECT_EFFECTS_SOURCE,
        TYPED_CONSTRUCTOR_RESOLVES_PROTOTYPE_BEFORE_OBJECT_EFFECTS_EXPECTED,
    );
}

const TYPED_SLICE_PRESERVES_BYTES_AND_LIVE_OVERLAP_ORDER_SOURCE: &str = r#"
var g = $262.createRealm().global;
for (var ctor of [Float32Array, g.Float32Array]) {
    var bits = new Uint32Array([0x7f800001, 0x7fffffff, 0xff800001, 0xffffffff]);
    var source = new ctor(bits.buffer);
    source.constructor = {[Symbol.species]: g.Float32Array};
    print(new Uint32Array(source.slice().buffer).join(','));
}
var bits = new Uint32Array([0x00000001, 0x7ff00000, 0xffffffff, 0xfff7ffff]);
var source = new Float64Array(bits.buffer);
print(new Uint32Array(source.slice().buffer).join(','));
var source = new Uint8Array([1,2,3,4]);
source.constructor = {[Symbol.species]: function(n) {return new Uint8Array(source.buffer, 1, n);}};
print(source.slice(0,3).join(',')); print(source.join(','));
var source = new Uint8Array([1,2,3,4]);
source.constructor = {[Symbol.species]: function(n) {return new Uint8Array(source.buffer, 0, n);}};
print(source.slice(1).join(',')); print(source.join(','));
var source = new Uint16Array([0,10,20,30]);
var destination = new Uint16Array([91,92,93,94,95]);
source = source.subarray(1);
source.constructor = {[Symbol.species]: function() {return new Uint16Array(destination.buffer,2,4);}};
print(source.slice(1).join(',')); print(destination.join(','));
var source = new Float32Array([NaN,1.5]);
source.constructor = {[Symbol.species]: Float64Array};
var result = source.slice(); print(result instanceof Float64Array); print(Number.isNaN(result[0])); print(result[1]);
var source = new Uint8Array([1,2,3,4]);
source.constructor = {[Symbol.species]: function(n) {$262.gc(); source[1]=9; return new Uint8Array(n);}};
print(source.slice(1).join(','));
var buffer = new ArrayBuffer(8, {maxByteLength:16});
var source = new Uint16Array(buffer); source.set([1,2,3,4]);
source.constructor = {[Symbol.species]: function(n) {buffer.resize(4); return new Uint16Array(n);}};
print(source.slice(1).join(','));
var shared = new SharedArrayBuffer(16); new Uint32Array(shared).set([0x7f800001,0x7fffffff,0xff800001,0xffffffff]);
print(new Uint32Array(new Float32Array(shared).slice().buffer).join(','));
"#;

const TYPED_SLICE_PRESERVES_BYTES_AND_LIVE_OVERLAP_ORDER_EXPECTED: &[&str] = &[
    "2139095041,2147483647,4286578689,4294967295",
    "2139095041,2147483647,4286578689,4294967295",
    "1,2146435072,4294967295,4294443007",
    "1,1,1",
    "1,1,1,1",
    "2,3,4",
    "2,3,4,4",
    "20,30,94,95",
    "91,20,30,94,95",
    "true",
    "true",
    "1.5",
    "9,3,4",
    "2,0,0",
    "2139095041,2147483647,4286578689,4294967295",
];

#[test]
fn regression_typed_slice_preserves_bytes_and_live_overlap_order() {
    assert_output_in_execution_modes(
        TYPED_SLICE_PRESERVES_BYTES_AND_LIVE_OVERLAP_ORDER_SOURCE,
        TYPED_SLICE_PRESERVES_BYTES_AND_LIVE_OVERLAP_ORDER_EXPECTED,
    );
    assert_output_in_execution_modes(
        r#"
            var buffer = new Uint8Array([1, 2]).buffer.transferToImmutable();
            var source = new Uint8Array(buffer);
            source.constructor = {[Symbol.species]: function () {return source;}};
            for (var end of [0, 1]) {
                try {source.slice(0, end); print('returned');}
                catch (error) {print(error instanceof TypeError);}
            }
            print(source.join(','));
            "#,
        &["true", "true", "1,2"],
    );
}
