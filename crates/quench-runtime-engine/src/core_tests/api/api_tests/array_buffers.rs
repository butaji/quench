//! Embedding API regressions: array buffers.

use super::*;

#[test]
fn regression_buffer_intrinsics_ignore_replaced_globals() {
    assert_output_in_execution_modes(
        r#"
            var constructors = [ArrayBuffer, SharedArrayBuffer, DataView];
            var prototypes = constructors.map(function(Constructor) {return Constructor.prototype;});
            var buffer = new ArrayBuffer(8);
            var reads = 0;
            for (var name of ['ArrayBuffer', 'SharedArrayBuffer', 'DataView']) {
                Object.defineProperty(globalThis, name, {configurable: true, get() {reads++; $262.gc(); throw 'global getter';}});
            }
            function Target() {}
            Target.prototype = null;
            for (var index = 0; index < constructors.length; index++) {
                var args = index === 2 ? [buffer] : [8];
                var result = Reflect.construct(constructors[index], args, Target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(result.byteLength);
            }
            print(new constructors[2](buffer).byteLength);
            print(reads);
            "#,
        &["true", "8", "true", "8", "true", "8", "8", "0"],
    );
}

#[test]
fn regression_buffer_fallback_uses_foreign_intrinsics() {
    assert_output_in_execution_modes(
        r#"
            var foreign = $262.createRealm();
            var names = ['ArrayBuffer', 'SharedArrayBuffer', 'DataView'];
            var constructors = [ArrayBuffer, SharedArrayBuffer, DataView];
            var prototypes = names.map(function(name) {return foreign.global[name].prototype;});
            foreign.evalScript('globalThis.Target = function Target() {}; Target.prototype = null;');
            var buffer = new ArrayBuffer(8);
            var reads = 0;
            for (var name of names) {
                Object.defineProperty(foreign.global, name, {configurable: true, get() {reads++; $262.gc(); throw 'foreign getter';}});
            }
            $262.gc();
            for (var index = 0; index < constructors.length; index++) {
                var result = Reflect.construct(constructors[index], index === 2 ? [buffer] : [8], foreign.global.Target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(result.byteLength);
            }
            print(reads);
            "#,
        &["true", "8", "true", "8", "true", "8", "0"],
    );
}

const REALM_OWNED_ARRAY_BUFFER_SOURCE: &str = r#""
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
"#;

#[test]
fn regression_array_buffer_intrinsics_and_backing_stores_are_realm_owned() {
    assert_output_in_execution_modes(
        REALM_OWNED_ARRAY_BUFFER_SOURCE,
        &[
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "false",
            "get [Symbol.species]",
            "true",
            "true",
            "2,3,4",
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
            "2,3,4",
            "1",
            "true",
            "true",
            "true",
            "true",
            "4",
            "true",
        ],
    );
}

const ARRAY_BUFFER_SLICE_RECHECK_SOURCE: &str = r#""
            for (var position of [0, 1]) {
              var buffer = new ArrayBuffer(8);
              var order = [];
              var start = { valueOf: function () {
                order.push('start');
                if (position === 0) { $262.detachArrayBuffer(buffer); $262.gc(); }
                return 1;
              } };
              var end = { valueOf: function () {
                order.push('end');
                if (position === 1) { $262.detachArrayBuffer(buffer); $262.gc(); }
                return 4;
              } };
              buffer.constructor = { [Symbol.species]: function (length) {
                order.push('species'); return new ArrayBuffer(length);
              } };
              try { buffer.slice(start, end); print('returned'); }
              catch (error) { print(error instanceof TypeError); }
              print(order.join(','));
              print(buffer.byteLength);
            }
            var buffer = new ArrayBuffer(3);
            var view = new Uint8Array(buffer);
            view.set([1, 2, 3]);
            buffer.constructor = { [Symbol.species]: function (length) {
              view[0] = 9; $262.gc(); return new ArrayBuffer(length);
            } };
            var start = { valueOf: function () { view[1] = 8; return 0; } };
            print(new Uint8Array(buffer.slice(start)).join(','));
            var buffer = new ArrayBuffer(4, { maxByteLength: 8 });
            new Uint8Array(buffer).set([1, 2, 3, 4]);
            var start = { valueOf: function () { buffer.resize(2); return 0; } };
            print(new Uint8Array(buffer.slice(start)).join(','));
            "#;

#[test]
fn regression_array_buffer_slice_rechecks_source_after_guest_effects() {
    assert_output_in_execution_modes(
        ARRAY_BUFFER_SLICE_RECHECK_SOURCE,
        &[
            "true",
            "start,end,species",
            "0",
            "true",
            "start,end,species",
            "0",
            "9,8,3",
            "1,2,0,0",
        ],
    );
}
