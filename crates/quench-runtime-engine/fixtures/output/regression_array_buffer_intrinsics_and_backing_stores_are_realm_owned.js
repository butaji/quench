
var g = $262.createRealm().global;
var A = g.ArrayBuffer;
var P = A.prototype;
print(P !== ArrayBuffer.prototype);
print(Object.getPrototypeOf(P) === g.Object.prototype);
print(Object.prototype.hasOwnProperty.call(P, 'slice'));
print(P.slice !== ArrayBuffer.prototype.slice);
print(Object.getPrototypeOf(P.slice) === g.Function.prototype);
print(A[Symbol.species] === A);
print(Object.getOwnPropertyDescriptor(A, 'prototype').writable);
print(Object.getOwnPropertyDescriptor(A, Symbol.species).get.name);
print(Object.getOwnPropertyDescriptor(P, 'byteLength').get !== Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, 'byteLength').get);
var a = new A(4);
new Uint8Array(a).set([1,2,3,4]);
print(a.slice(1).constructor === A);
print(new Uint8Array(a.slice(1)).join(','));
class ForeignSubclass extends A {}
print(new ForeignSubclass(3).slice().constructor === ForeignSubclass);
print(g.eval('new Uint8Array([5,6]).buffer.constructor === ArrayBuffer'));
print(new g.Uint8Array([5,6]).buffer.constructor === A);
print(new Uint8Array(new g.Uint8Array([5,6])).buffer.constructor === ArrayBuffer);
a.constructor = undefined;
print(Object.getPrototypeOf(ArrayBuffer.prototype.slice.call(a)) === ArrayBuffer.prototype);
print(Object.getPrototypeOf(P.slice.call(new ArrayBuffer(2))) === ArrayBuffer.prototype);
var local = new ArrayBuffer(2); local.constructor = undefined;
print(Object.getPrototypeOf(P.slice.call(local)) === P);
var home = ArrayBuffer.prototype;
var saved = ArrayBuffer;
g.ArrayBuffer = function () {throw new Error('mutable global observed');};
P.constructor = function () {throw new Error('mutable prototype constructor observed');};
print(Object.getPrototypeOf(P.slice.call(a)) === P);
a.constructor = {[Symbol.species]: null};
print(Object.getPrototypeOf(P.slice.call(a)) === P);
print(Object.getPrototypeOf(new g.Uint8Array(1).buffer) === P);
var speciesCalls=0;
a.constructor = {[Symbol.species]: function(n) {speciesCalls++; $262.gc(); return new A(n);}};
print(new Uint8Array(a.slice(1)).join(','));
print(speciesCalls);

print(Object.getPrototypeOf(new A(2).transfer()) === P);
print(Object.getPrototypeOf(ArrayBuffer.prototype.transfer.call(new A(2))) === ArrayBuffer.prototype);
var resizable = new A(2, {maxByteLength: 4}).transfer(3);
print(Object.getPrototypeOf(resizable) === P);
print(resizable.resizable);
print(resizable.maxByteLength);
print(Object.getPrototypeOf(new A(2).transferToFixedLength(3)) === P);

// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: false
// expect: get [Symbol.species]
// expect: true
// expect: true
// expect: 2,3,4
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 2,3,4
// expect: 1
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 4
// expect: true
