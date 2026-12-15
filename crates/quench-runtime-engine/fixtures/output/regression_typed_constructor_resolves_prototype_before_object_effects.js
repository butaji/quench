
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

// expect: prototype,length
// expect: true
// expect: prototype,length
// expect: true
// expect: prototype,length
// expect: true
// expect: prototype,length
// expect: true
// expect: prototype error
// expect: prototype
// expect: true
// expect: 
// expect: true
// expect: length error
// expect: true
// expect: true
// expect: prototype,offset
// expect: true
// expect: 0
// repeat: 3 true
// expect: 1,2
