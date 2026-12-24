let q = [2, , 1];
console.log(q.length, typeof q[1], 1 in q, q.map(x => typeof x).join());
let r = [null];
console.log(r[0] === null, JSON.parse('null') === null, String(null), JSON.stringify(r), [null].map(x => x === null).join());
console.log(Object.getPrototypeOf(Object.prototype) === null);
try { z; let z = 1; } catch (e) { console.log(e.name); }
function h() { return w; }
try { h(); } catch (e) { console.log(e.name); }
let w = 1;
console.log([1,,2].indexOf(undefined), Object.keys([1,,2]).join());

function checkEquality(a, b, strict, loose, same) {
  if ((a === b) !== strict || (a == b) !== loose || Object.is(a, b) !== same)
    throw new Error("equality mismatch");
}
checkEquality(0, -0, true, true, false);
checkEquality(NaN, NaN, false, false, true);
checkEquality(42, 42.5, false, false, false);
checkEquality(42, "42", false, true, false);
checkEquality(0, false, false, true, false);
checkEquality(0, null, false, false, false);
checkEquality(undefined, null, false, true, false);
checkEquality(1n, 1, false, true, false);
checkEquality({}, {}, false, false, false);
checkEquality(r, r, true, true, true);
let lengths = [1, 2, 3];
lengths.length = "2";
if (lengths.length !== 2) throw new Error("numeric string length");
try {
  lengths.length = 1.5;
  throw new Error("fractional length accepted");
} catch (e) {
  if (!(e instanceof RangeError)) throw e;
}
let text = JSON.stringify([1, null, , { a: null }]);
if (text !== '[1,null,null,{"a":null}]') throw new Error("null in a constant list: " + text);
// null and a hole are one object each: a literal that holds them must hold those, not a copy.
const held = [1, null, , 3];
if (held[1] !== null || typeof held[2] !== "undefined" || 2 in held || Object.keys(held).join() !== "0,1,3") throw new Error("null or a hole in a literal was copied");

function zeroOnRight(x) { return x === 0; }
function zeroOnLeft(x) { return 0 !== x; }
function numericCase(x) { switch (x) { case 0: return true; default: return false; } }
for (const x of [0, -0, 0.5, NaN, Infinity, "0", false, null, undefined, 0n, {}, new Number(0)]) {
  const zero = Object.is(x, 0) || Object.is(x, -0);
  if (zeroOnRight(x) !== zero || zeroOnLeft(x) === zero || numericCase(x) !== zero)
    throw new Error("strict numeric equality");
}
let calls = 0;
function nextNumber() { calls++; return 0.5; }
if (0.5 !== nextNumber() || nextNumber() !== 0.5 || calls !== 2) throw new Error("numeric literal evaluation");
if (!(0 == "0") || 0 === "0") throw new Error("loose and strict equality");
