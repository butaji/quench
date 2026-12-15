// forms: Specialized

const out = [];
const bytes = values => new Uint8ClampedArray(values).join(",");
out.push(bytes([-1, 0.5, 1.5, 2.5, 255.5, NaN, Infinity]));
out.push(new Float32Array([16777217, -2.5]).join(","));
out.push(1 / new Float64Array([-0])[0]);
const values = [1, {valueOf() { values[2] = 99; return 2; }}, 3];
out.push(bytes(values));
const own = [1, 2];
own[Symbol.iterator] = function* () { yield 42; };
out.push(bytes(own));
const getter = [1, 2];
Object.defineProperty(getter, 0, { get() { getter[1] = 5; return 4; } });
out.push(bytes(getter));
const next = Object.getPrototypeOf([][Symbol.iterator]());
const original = next.next;
next.next = function() { return {done: true}; };
const empty = bytes([1, 2]);
next.next = original;
out.push(empty.length);
print(out.join("|"));
// expect: 0,0,2,2,255,0,255|16777216,-2.5|-Infinity|1,2,3|42|4,5|0
