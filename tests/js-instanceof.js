// instanceof reads Symbol.hasInstance and prototype through sites: every way either can change must still be seen.
function eq(a, b, what) { if (a !== b) throw new Error(what + ': ' + a + ' is not ' + b); }
function is(v, f) { return v instanceof f; }
function A() {} function B() {} B.prototype = new A();
class C {} class D extends C {}
var a = new A(), b = new B(), d = new D();
for (var i = 0; i < 6000; i++) {
  eq(is(a, A), true, 'own'); eq(is(b, A), true, 'chain'); eq(is(a, B), false, 'other'); eq(is(3, A), false, 'number');
  eq(is(d, C), true, 'class'); eq(is(d, D), true, 'derived'); eq(is({}, D), false, 'plain'); eq(is(undefined, C), false, 'undefined');
}
var old = A.prototype;
A.prototype = {}; eq(is(a, A), false, 'prototype replaced');
A.prototype = old; eq(is(a, A), true, 'prototype put back');
Object.setPrototypeOf(b, null); eq(is(b, A), false, 'proto of the value changed');
eq(is(a, A.bind(null)), true, 'bound'); eq(is(d, new Proxy(D, {})), true, 'proxy');
eq(is(new Proxy(d, {}), D), true, 'proxy value');
Object.defineProperty(C, Symbol.hasInstance, { value: function () { return true; }, configurable: true });
eq(is(1, C), true, 'own hasInstance'); eq(is(1, D), true, 'inherited hasInstance');
delete C[Symbol.hasInstance]; eq(is(1, D), false, 'hasInstance gone');
var own = Object.create(Function.prototype, { [Symbol.hasInstance]: { value: function () { return 1; } } });
Object.setPrototypeOf(A, own); eq(is(1, A), true, 'hasInstance of a new parent');
Object.setPrototypeOf(A, null); eq(is(a, A), true, 'no hasInstance at all');
Object.setPrototypeOf(A, Function.prototype); eq(is(a, A), true, 'usual again');
function fails(v, f, what) { var said; try { is(v, f); } catch (e) { said = e instanceof TypeError; } eq(said, true, what); }
fails(a, 1, 'number on the right'); fails(a, {}, 'object on the right'); fails(a, function () {}.bind.call, 'not an object prototype');
A.prototype = 1; fails(a, A, 'number for prototype'); eq(is(1, A), false, 'a number is no instance even so');
console.log('js instanceof ok');
